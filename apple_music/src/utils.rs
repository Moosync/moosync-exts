use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::duration_to_proto,
    extensions_proto::struct_proto::google::protobuf::value::Kind,
    extensions_proto::struct_proto::google::protobuf::{
        ListValue, Struct as ProtoStruct, Value as ProtoValue,
    },
    types::{Album, Artist, InnerSong, Playlist, PreferenceData, Song, SongType},
};
use m3u8_rs::{ByteRange, Map, parse_media_playlist_res};
use ramdl::api::{search, songs};
use serde::de::DeserializeOwned;
use serde_json::Value as JsonValue;
use std::time::Duration;
use url::{Url, form_urlencoded};

use crate::matching::{CatalogTrackCandidate, EXTENSION_PACKAGE_NAME};

const TOKEN_PARAM_NAMES: &[&str] = &["media-user-token", "media_user_token", "token"];

pub fn google_value_to_serde(v: ProtoValue) -> JsonValue {
    match v.kind {
        Some(Kind::NullValue(_)) => JsonValue::Null,
        Some(Kind::NumberValue(n)) => JsonValue::Number(
            serde_json::Number::from_f64(n).unwrap_or(serde_json::Number::from(0)),
        ),
        Some(Kind::StringValue(s)) => JsonValue::String(s),
        Some(Kind::BoolValue(b)) => JsonValue::Bool(b),
        Some(Kind::StructValue(s)) => google_struct_to_serde(s),
        Some(Kind::ListValue(l)) => {
            JsonValue::Array(l.values.into_iter().map(google_value_to_serde).collect())
        }
        None => JsonValue::Null,
    }
}

pub fn google_struct_to_serde(s: ProtoStruct) -> JsonValue {
    let mut map = serde_json::Map::new();
    for (k, v) in s.fields {
        map.insert(k, google_value_to_serde(v));
    }
    JsonValue::Object(map)
}

pub fn serde_to_google_value(v: JsonValue) -> ProtoValue {
    let kind = match v {
        JsonValue::Null => Some(Kind::NullValue(0)),
        JsonValue::Bool(b) => Some(Kind::BoolValue(b)),
        JsonValue::Number(n) => Some(Kind::NumberValue(n.as_f64().unwrap_or(0.0))),
        JsonValue::String(s) => Some(Kind::StringValue(s)),
        JsonValue::Array(a) => Some(Kind::ListValue(ListValue {
            values: a.into_iter().map(serde_to_google_value).collect(),
        })),
        JsonValue::Object(o) => {
            let fields = o
                .into_iter()
                .map(|(k, v)| (k, serde_to_google_value(v)))
                .collect();
            Some(Kind::StructValue(ProtoStruct { fields }))
        }
    };
    ProtoValue { kind }
}

pub fn cast_prefdata<T: DeserializeOwned>(prefs: PreferenceData) -> MoosyncResult<Option<T>> {
    let value = prefs
        .value
        .map(google_value_to_serde)
        .unwrap_or(JsonValue::Null);
    let res: Option<T> =
        serde_json::from_value(value).map_err(|e| MoosyncError::String(e.to_string()))?;
    Ok(res)
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn extract_from_query(query: &str) -> Option<String> {
    let safe_query = query.replace('+', "%2B");
    for (key, value) in form_urlencoded::parse(safe_query.as_bytes()) {
        if TOKEN_PARAM_NAMES.contains(&key.as_ref()) {
            return non_empty(&value);
        }
    }
    None
}

pub fn extract_media_user_token(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.contains(';') {
        for pair in trimmed.split(';') {
            if let Some((name, value)) = pair.trim().split_once('=') {
                if TOKEN_PARAM_NAMES.contains(&name.trim()) {
                    return non_empty(value);
                }
            }
        }
        return None;
    }

    if let Some((_, query)) = trimmed.split_once('?') {
        let query_part = query.split('#').next().unwrap_or(query);
        if let Some(token) = extract_from_query(query_part) {
            return Some(token);
        }
    }

    if trimmed.contains('&') {
        if let Some(token) = extract_from_query(trimmed) {
            return Some(token);
        }
    }

    if let Some((name, value)) = trimmed.split_once('=') {
        let clean_name = name.trim();
        if TOKEN_PARAM_NAMES.contains(&clean_name) {
            return non_empty(value);
        }
    }

    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("moosync://")
    {
        return None;
    }

    non_empty(trimmed)
}

pub fn strip_id_prefix<'a>(raw_id: &'a str, entity_prefix: Option<&str>) -> &'a str {
    let mut id = raw_id
        .trim_start_matches("app.moosync.apple.music:")
        .trim_start_matches("applemusic:");
    if let Some(prefix) = entity_prefix {
        id = id.trim_start_matches(prefix);
    }
    id.trim_start_matches("applemusic:")
}

pub fn format_artwork_url(template: &str, size: u32) -> String {
    template
        .replace("{w}", &size.to_string())
        .replace("{h}", &size.to_string())
        .replace("{f}", "jpg")
        .replace("{c}", "")
}

fn next_contiguous_end(prev_end: Option<u64>, raw: &ByteRange) -> Option<u64> {
    if raw.length == 0 {
        return None;
    }
    let expected_start = match prev_end {
        Some(end) => end.checked_add(1)?,
        None => 0,
    };
    let start = raw.offset.unwrap_or(expected_start);
    if start != expected_start {
        return None;
    }
    start.checked_add(raw.length - 1)
}

fn try_resolve_single_mp4_url(
    base_url: &Url,
    map: &Map,
    segments: &[m3u8_rs::MediaSegment],
) -> Option<String> {
    let map_url = base_url.join(&map.uri).ok()?;
    let mut prev_end = if let Some(ref map_range) = map.byte_range {
        Some(next_contiguous_end(None, map_range)?)
    } else {
        None
    };

    for segment in segments {
        let seg_url = base_url.join(&segment.uri).ok()?;
        if seg_url != map_url {
            return None;
        }
        let seg_range = segment.byte_range.as_ref()?;
        prev_end = Some(next_contiguous_end(prev_end, seg_range)?);
    }

    prev_end?;
    Some(map_url.to_string())
}

pub fn resolve_m3u8_stream(m3u8_url: &str, m3u8_bytes: &[u8]) -> Option<(String, String)> {
    let playlist = parse_media_playlist_res(m3u8_bytes).ok()?;
    let base_url = Url::parse(m3u8_url).ok()?;

    let mut pssh: Option<String> = None;
    let mut single_map: Option<&Map> = None;
    let mut multiple_maps = false;

    for segment in &playlist.segments {
        if pssh.is_none() {
            if let Some(ref key) = segment.key {
                if let Some(ref uri) = key.uri {
                    if !uri.starts_with("skd://") {
                        pssh = Some(uri.clone());
                    }
                }
            }
        }
        if let Some(ref map) = segment.map {
            if single_map.is_none() {
                single_map = Some(map);
            } else {
                multiple_maps = true;
            }
        }
    }

    let pssh = pssh?;
    let stream_url = if !multiple_maps {
        single_map
            .and_then(|map| try_resolve_single_mp4_url(&base_url, map, &playlist.segments))
            .unwrap_or_else(|| m3u8_url.to_string())
    } else {
        m3u8_url.to_string()
    };

    Some((stream_url, pssh))
}

pub fn song_from_ramdl(song: &songs::Songs) -> Song {
    let id = format!("applemusic:{}", song.id);
    let attr = &song.attributes;
    let cover = format_artwork_url(&attr.artwork.url, 600);
    let duration = Some(duration_to_proto(Duration::from_millis(
        attr.duration_in_millis,
    )));

    let album = attr.album_name.as_ref().map(|name| Album {
        album_name: Some(name.clone()),
        album_artist: Some(attr.artist_name.clone()),
        album_coverpath_high: Some(cover.clone()),
        ..Default::default()
    });

    let artist = Artist {
        artist_name: Some(attr.artist_name.clone()),
        artist_coverpath: Some(cover.clone()),
        ..Default::default()
    };

    Song {
        song: Some(InnerSong {
            id: Some(id),
            title: Some(attr.name.clone()),
            duration,
            r#type: SongType::Url as i32,
            url: Some(attr.url.clone()),
            playback_url: None,
            song_cover_path_high: Some(cover),
            track_no: attr.track_number.map(|n| n as f64),
            date: attr.release_date.clone(),
            ..Default::default()
        }),
        album,
        artists: vec![artist],
        ..Default::default()
    }
}

pub fn song_from_search(song: &search::Song) -> Song {
    let id = format!("applemusic:{}", song.id);
    let attr = &song.attributes;
    let cover = format_artwork_url(&attr.artwork.url, 600);
    let duration = duration_to_proto(Duration::from_millis(attr.duration_in_millis as u64));

    let album = Album {
        album_name: Some(attr.album_name.clone()),
        album_artist: Some(attr.artist_name.clone()),
        album_coverpath_high: Some(cover.clone()),
        ..Default::default()
    };

    let artist = Artist {
        artist_name: Some(attr.artist_name.clone()),
        artist_coverpath: Some(cover.clone()),
        ..Default::default()
    };

    Song {
        song: Some(InnerSong {
            id: Some(id),
            title: Some(attr.name.clone()),
            duration: Some(duration),
            r#type: SongType::Url as i32,
            url: Some(attr.url.clone()),
            playback_url: None,
            song_cover_path_high: Some(cover),
            track_no: Some(attr.track_number as f64),
            date: Some(attr.release_date.clone()),
            ..Default::default()
        }),
        album: Some(album),
        artists: vec![artist],
        ..Default::default()
    }
}

pub fn album_from_search(album: &search::Album) -> Album {
    let id = format!("applemusic:album:{}", album.id);
    let attr = &album.attributes;
    let cover = format_artwork_url(&attr.artwork.url, 600);

    Album {
        album_id: Some(id),
        album_name: Some(attr.name.clone()),
        album_artist: Some(attr.artist_name.clone()),
        album_coverpath_high: Some(cover),
        album_song_count: attr.track_count as f64,
        year: Some(attr.release_date.clone()),
        extension: Some(EXTENSION_PACKAGE_NAME.into()),
        ..Default::default()
    }
}

pub fn artist_from_search(artist: &search::Artist) -> Artist {
    let id = format!("applemusic:artist:{}", artist.id);
    let cover = artist
        .attributes
        .artwork
        .as_ref()
        .map(|a| format_artwork_url(&a.url, 600));

    Artist {
        artist_id: Some(id),
        artist_name: Some(artist.attributes.name.clone()),
        artist_coverpath: cover,
        extension: Some(EXTENSION_PACKAGE_NAME.into()),
        ..Default::default()
    }
}

pub fn playlist_from_search(playlist: &search::Playlist) -> Playlist {
    let id = format!("applemusic:playlist:{}", playlist.id);
    let attr = &playlist.attributes;
    let cover = attr
        .artwork
        .as_ref()
        .map(|a| format_artwork_url(&a.url, 600));
    let desc = attr
        .description
        .as_ref()
        .and_then(|d| d.short.clone().or_else(|| d.standard.clone()));

    Playlist {
        playlist_id: Some(id),
        playlist_name: attr.name.clone(),
        playlist_coverpath: cover,
        playlist_desc: desc,
        extension: Some(EXTENSION_PACKAGE_NAME.into()),
        ..Default::default()
    }
}

pub fn library_playlist_from_json(item: &JsonValue) -> Option<Playlist> {
    let raw_id = item.get("id").and_then(JsonValue::as_str)?;
    let attrs = item.get("attributes")?;
    let name = attrs
        .get("name")
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string();
    let cover = attrs
        .get("artwork")
        .and_then(|artwork| artwork.get("url"))
        .and_then(JsonValue::as_str)
        .map(|url| format_artwork_url(url, 600));
    let desc = attrs
        .get("description")
        .and_then(|d| d.get("standard").or_else(|| d.get("short")))
        .and_then(JsonValue::as_str)
        .map(ToString::to_string);

    Some(Playlist {
        playlist_id: Some(format!("applemusic:playlist:{raw_id}")),
        playlist_name: name,
        playlist_coverpath: cover,
        playlist_desc: desc,
        extension: Some(EXTENSION_PACKAGE_NAME.into()),
        ..Default::default()
    })
}

pub fn catalog_song_from_json(item: &JsonValue) -> Option<Song> {
    if let Ok(song) = serde_json::from_value::<songs::Songs>(item.clone()) {
        return Some(song_from_ramdl(&song));
    }
    let item_type = item.get("type").and_then(JsonValue::as_str);
    if matches!(item_type, None | Some("songs") | Some("library-songs")) {
        return library_song_from_json(item);
    }
    None
}

pub fn candidate_from_search_json(item: &JsonValue) -> Option<CatalogTrackCandidate> {
    let id = item
        .get("id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let attrs = item.get("attributes")?;
    let title = attrs
        .get("name")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let artist = attrs
        .get("artistName")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    let album = attrs
        .get("albumName")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let duration_ms = attrs.get("durationInMillis").and_then(JsonValue::as_u64);

    Some(CatalogTrackCandidate {
        id,
        title,
        artist,
        album,
        duration_ms,
    })
}

pub fn library_song_from_json(item: &JsonValue) -> Option<Song> {
    let attrs = item.get("attributes")?;
    let song_id = attrs
        .get("playParams")
        .and_then(|pp| pp.get("catalogId"))
        .and_then(JsonValue::as_str)
        .or_else(|| item.get("id").and_then(JsonValue::as_str))?;

    let title = attrs
        .get("name")
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string();
    let artist_name = attrs
        .get("artistName")
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string();
    let album_name = attrs
        .get("albumName")
        .and_then(JsonValue::as_str)
        .map(ToString::to_string);
    let cover = attrs
        .get("artwork")
        .and_then(|artwork| artwork.get("url"))
        .and_then(JsonValue::as_str)
        .map(|url| format_artwork_url(url, 600));
    let duration = attrs
        .get("durationInMillis")
        .and_then(JsonValue::as_u64)
        .map(|ms| duration_to_proto(Duration::from_millis(ms)));
    let track_no = attrs.get("trackNumber").and_then(JsonValue::as_f64);
    let date = attrs
        .get("releaseDate")
        .and_then(JsonValue::as_str)
        .map(ToString::to_string);
    let url = attrs
        .get("url")
        .and_then(JsonValue::as_str)
        .map(ToString::to_string);

    let album = album_name.map(|name| Album {
        album_name: Some(name),
        album_artist: Some(artist_name.clone()),
        album_coverpath_high: cover.clone(),
        ..Default::default()
    });

    let artist = Artist {
        artist_name: Some(artist_name),
        artist_coverpath: cover.clone(),
        ..Default::default()
    };

    Some(Song {
        song: Some(InnerSong {
            id: Some(format!("applemusic:{song_id}")),
            title: Some(title),
            duration,
            r#type: SongType::Url as i32,
            url,
            playback_url: None,
            song_cover_path_high: cover,
            track_no,
            date,
            ..Default::default()
        }),
        album,
        artists: vec![artist],
        ..Default::default()
    })
}
