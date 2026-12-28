//! Cover art resolution and upload helpers for local tracks in Discord Rich Presence.

use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD};
use moosync_edk::{
    api::{get_cache, get_trimmed_pref, set_cache_with_ttl},
    http,
    types::Song,
};
use serde_json::Value;
use url::form_urlencoded;

fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn read_local_thumbnail(song: &Song) -> Option<(String, Vec<u8>)> {
    let song_inner = song.song.as_ref()?;
    let raw_path = song_inner
        .song_cover_path_high
        .as_deref()
        .or(song_inner.song_cover_path_low.as_deref())
        .or_else(|| {
            song.album.as_ref().and_then(|a| {
                a.album_coverpath_high
                    .as_deref()
                    .or(a.album_coverpath_low.as_deref())
            })
        })?;
    if raw_path.is_empty() || is_http_url(raw_path) {
        return None;
    }

    let filename = Path::new(raw_path).file_name()?.to_string_lossy().to_string();
    let mapped_path = format!("/thumbnails/{filename}");
    let bytes = std::fs::read(&mapped_path)
        .or_else(|_| std::fs::read(raw_path))
        .ok()?;
    (!bytes.is_empty()).then_some((filename, bytes))
}

fn upload_to_imgbb(api_key: &str, bytes: &[u8]) -> Option<String> {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("key", api_key)
        .append_pair("expiration", "86400")
        .finish();
    let url = format!("https://api.imgbb.com/1/upload?{query}");
    let body = form_urlencoded::Serializer::new(String::new())
        .append_pair("image", &STANDARD.encode(bytes))
        .finish();
    let req = http::HttpRequest::post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body.into_bytes());
    let resp = http::request(&req).ok()?;
    if !resp.is_success() {
        return None;
    }
    let parsed: Value = resp.json().ok()?;
    parsed
        .get("data")?
        .get("url")?
        .as_str()
        .filter(|u| is_http_url(u))
        .map(ToString::to_string)
}

fn upload_to_litterbox(filename: &str, bytes: &[u8]) -> Option<String> {
    let boundary = "----MoosyncDiscordCoverBoundary";
    let mut body = Vec::with_capacity(bytes.len() + 256);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"reqtype\"\r\n\r\nfileupload\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"time\"\r\n\r\n24h\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"fileToUpload\"; filename=\"{filename}\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = http::HttpRequest::post("https://litterbox.catbox.moe/resources/internals/api.php")
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body);
    let resp = http::request(&req).ok()?;
    if !resp.is_success() {
        return None;
    }
    let url = resp.text().ok()?.trim().to_string();
    is_http_url(&url).then_some(url)
}

pub fn upload_local_cover_art(song: &Song) -> Option<String> {
    let (filename, bytes) = read_local_thumbnail(song)?;
    let cache_key = format!("discord_upload:{filename}");
    if let Ok(Some(url)) = get_cache::<String>(&cache_key)
        && is_http_url(&url)
    {
        return Some(url);
    }

    let uploaded_url = match get_trimmed_pref("imgbb_api_key") {
        Some(api_key) => {
            upload_to_imgbb(&api_key, &bytes).or_else(|| upload_to_litterbox(&filename, &bytes))
        }
        None => upload_to_litterbox(&filename, &bytes),
    }?;

    let _ = set_cache_with_ttl(&cache_key, &uploaded_url, Some(82800));
    Some(uploaded_url)
}

pub fn fetch_local_cover_art(song: &Song) -> Option<String> {
    let title = song
        .song
        .as_ref()
        .and_then(|s| s.title.as_deref())
        .map(str::trim)
        .unwrap_or_default();
    let artist = song
        .artists
        .first()
        .and_then(|a| a.artist_name.as_deref())
        .map(str::trim)
        .unwrap_or_default();
    let album = song
        .album
        .as_ref()
        .and_then(|a| a.album_name.as_deref())
        .map(str::trim)
        .unwrap_or_default();

    let query = match (artist.is_empty(), album.is_empty(), title.is_empty()) {
        (false, false, _) => format!("{artist} {album}"),
        (false, true, false) => format!("{artist} {title}"),
        (true, false, _) => album.to_string(),
        (true, true, false) => title.to_string(),
        (false, true, true) => artist.to_string(),
        (true, true, true) => return None,
    };

    let cache_key = format!("discord_cover:{}", query.to_lowercase());
    if let Ok(Some(url)) = get_cache::<String>(&cache_key)
        && !url.is_empty()
    {
        return Some(url);
    }

    let qs = form_urlencoded::Serializer::new(String::new())
        .append_pair("q", &query)
        .append_pair("limit", "1")
        .finish();
    let url = format!("https://api.deezer.com/search?{qs}");
    let resp = http::get(&url, None).ok()?;
    if !resp.is_success() {
        return None;
    }

    let parsed: Value = resp.json().ok()?;
    let album_obj = parsed.get("data")?.as_array()?.first()?.get("album")?;
    let cover_url = album_obj
        .get("cover_big")
        .or_else(|| album_obj.get("cover_medium"))
        .or_else(|| album_obj.get("cover"))
        .and_then(Value::as_str)
        .filter(|u| is_http_url(u))?
        .to_string();

    let _ = set_cache_with_ttl(&cache_key, &cover_url, Some(86400));
    Some(cover_url)
}
