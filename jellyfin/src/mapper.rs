use std::collections::HashMap;

use jellyfin_openapi::models::{BaseItemDto, LyricDto, MediaStreamType};
use moosync_edk::types::{
    Album, Artist, Duration, Genre, InnerSong, LyricLine, Lyrics, PlaybackUrl, Playlist, Song,
    SongType,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use url::Url;

const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub fn encode_component(value: &str) -> String {
    utf8_percent_encode(value, URI_COMPONENT).to_string()
}

pub const PACKAGE_NAME: &str = "app.moosync.jellyfin";
pub const CLIENT_NAME: &str = "Moosync";
pub const DEVICE_NAME: &str = "Moosync";
pub const CLIENT_VERSION: &str = "0.1.0";

pub const VIRTUAL_ALL_SONGS: &str = "virtual:all_songs";
pub const VIRTUAL_FAVORITES: &str = "virtual:favorites";
pub const VIRTUAL_RECENTLY_ADDED: &str = "virtual:recently_added";
pub const VIRTUAL_MOST_PLAYED: &str = "virtual:most_played";

const KNOWN_PREFIXES: &[&str] = &[
    "extension://app.moosync.jellyfin.rs/",
    "extension://app.moosync.jellyfin.ts/",
    "extension://app.moosync.jellyfin/",
    "app.moosync.jellyfin.rs:",
    "app.moosync.jellyfin.ts:",
    "app.moosync.jellyfin:",
    "jellyfin:",
    "emby:",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioQuality {
    #[default]
    Original,
    Bitrate320,
    Bitrate192,
    Bitrate128,
}

impl AudioQuality {
    pub fn from_pref(value: &str) -> Self {
        match value.trim() {
            "320" => Self::Bitrate320,
            "192" => Self::Bitrate192,
            "128" => Self::Bitrate128,
            _ => Self::Original,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Bitrate320 => "320",
            Self::Bitrate192 => "192",
            Self::Bitrate128 => "128",
        }
    }

    pub fn max_bitrate_bps(self) -> Option<u32> {
        match self {
            Self::Original => None,
            Self::Bitrate320 => Some(320_000),
            Self::Bitrate192 => Some(192_000),
            Self::Bitrate128 => Some(128_000),
        }
    }
}

pub fn opt_str(value: &Option<Option<String>>) -> Option<&str> {
    value.as_ref().and_then(|inner| inner.as_deref())
}

pub fn opt_string(value: &Option<Option<String>>) -> Option<String> {
    opt_str(value).map(str::to_string)
}

pub fn opt_val<T: Copy>(value: &Option<Option<T>>) -> Option<T> {
    value.as_ref().and_then(|inner| *inner)
}

pub fn opt_slice<T>(value: &Option<Option<Vec<T>>>) -> &[T] {
    value
        .as_ref()
        .and_then(|inner| inner.as_deref())
        .unwrap_or(&[])
}

pub fn opt_map<'a, K, V>(value: &'a Option<Option<HashMap<K, V>>>) -> Option<&'a HashMap<K, V>> {
    value.as_ref().and_then(|inner| inner.as_ref())
}

pub fn normalize_server_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Server URL cannot be empty".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid server URL '{trimmed}': {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!(
            "Unsupported URL scheme '{}' (use http or https)",
            parsed.scheme()
        ));
    }
    Ok(trimmed.to_string())
}

pub fn strip_item_id(raw: &str) -> String {
    let mut current = raw.trim();
    for prefix in KNOWN_PREFIXES {
        if let Some(stripped) = current.strip_prefix(prefix) {
            current = stripped;
            break;
        }
    }
    current.trim().to_string()
}

pub fn is_jellyfin_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    KNOWN_PREFIXES.iter().any(|prefix| trimmed.starts_with(prefix))
}

fn escape_header(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn build_auth_header(device_id: &str, token: Option<&str>) -> String {
    let mut header = format!(
        "MediaBrowser Client=\"{}\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\"",
        escape_header(CLIENT_NAME),
        escape_header(DEVICE_NAME),
        escape_header(device_id),
        escape_header(CLIENT_VERSION),
    );
    if let Some(tok) = token.filter(|t| !t.is_empty()) {
        header.push_str(&format!(", Token=\"{}\"", escape_header(tok)));
    }
    header
}

pub fn build_stream_url(
    base_url: &str,
    item_id: &str,
    user_id: &str,
    device_id: &str,
    token: &str,
    quality: AudioQuality,
) -> String {
    let base = base_url.trim_end_matches('/');
    let id = encode_component(item_id);
    let tok = encode_component(token);
    if let Some(max_bitrate) = quality.max_bitrate_bps() {
        let uid = encode_component(user_id);
        let dev = encode_component(device_id);
        format!(
            "{base}/Audio/{id}/universal?UserId={uid}&DeviceId={dev}&MaxStreamingBitrate={max_bitrate}&Container=opus,mp3,aac,m4a,flac,wav,ogg&TranscodingContainer=mp3&TranscodingProtocol=http&AudioCodec=mp3&api_key={tok}"
        )
    } else {
        format!("{base}/Audio/{id}/stream?static=true&api_key={tok}")
    }
}

pub fn build_image_url(
    base_url: &str,
    item_id: &str,
    image_type: &str,
    max_width: u32,
    tag: Option<&str>,
) -> String {
    let base = base_url.trim_end_matches('/');
    let mut url = format!(
        "{base}/Items/{}/Images/{}?maxWidth={max_width}",
        encode_component(item_id),
        encode_component(image_type)
    );
    if let Some(t) = tag.filter(|s| !s.is_empty()) {
        url.push_str("&tag=");
        url.push_str(&encode_component(t));
    }
    url
}

pub fn build_remote_url(base_url: &str, item_id: &str, server_id: Option<&str>) -> String {
    let base = base_url.trim_end_matches('/');
    let mut url = format!("{base}/web/index.html#!/details?id={}", encode_component(item_id));
    if let Some(sid) = server_id.filter(|s| !s.is_empty()) {
        url.push_str("&serverId=");
        url.push_str(&encode_component(sid));
    }
    url
}

pub fn build_quick_connect_url(base_url: &str) -> String {
    format!("{}/web/index.html#!/mypreferencesquickconnect", base_url.trim_end_matches('/'))
}

pub fn ticks_to_secs_nanos(ticks: u64) -> (i64, i32) {
    ((ticks / 10_000_000) as i64, ((ticks % 10_000_000) * 100) as i32)
}

pub fn secs_to_ticks(secs: f64) -> u64 {
    if !secs.is_finite() || secs <= 0.0 {
        return 0;
    }
    (secs * 10_000_000.0).round() as u64
}

pub fn parse_offset(page_token: Option<&str>) -> u64 {
    page_token.and_then(|t| t.trim().parse::<u64>().ok()).unwrap_or(0)
}

pub fn next_offset_token(start_index: u64, fetched_count: usize, total_count: u64) -> Option<String> {
    let next = start_index + fetched_count as u64;
    (fetched_count > 0 && next < total_count).then(|| next.to_string())
}

pub fn map_duration(ticks: Option<u64>) -> Option<Duration> {
    let (seconds, nanos) = ticks_to_secs_nanos(ticks?);
    Some(Duration { seconds, nanos })
}

pub fn pick_item_cover_urls(base_url: &str, item: &BaseItemDto) -> (Option<String>, Option<String>) {
    if let (Some(tag), Some(id)) = (
        opt_map(&item.image_tags).and_then(|tags| tags.get("Primary")),
        item.id.as_deref(),
    ) {
        return (
            Some(build_image_url(base_url, id, "Primary", 1000, Some(tag))),
            Some(build_image_url(base_url, id, "Primary", 300, Some(tag))),
        );
    }
    if let Some(album_id) = opt_str(&item.album_id).filter(|s| !s.is_empty()) {
        let tag = opt_str(&item.album_primary_image_tag);
        return (
            Some(build_image_url(base_url, album_id, "Primary", 1000, tag)),
            Some(build_image_url(base_url, album_id, "Primary", 300, tag)),
        );
    }
    if let (Some(tag), Some(id)) = (opt_slice(&item.backdrop_image_tags).first(), item.id.as_deref()) {
        return (
            Some(build_image_url(base_url, id, "Backdrop", 1000, Some(tag))),
            Some(build_image_url(base_url, id, "Backdrop", 300, Some(tag))),
        );
    }
    (None, None)
}

pub fn map_song(base_url: &str, item: &BaseItemDto) -> Song {
    let id = item.id.clone().unwrap_or_default();
    let (cover_high, cover_low) = pick_item_cover_urls(base_url, item);
    let source = opt_slice(&item.media_sources).first();
    let audio = source.and_then(|s| {
        opt_slice(&s.media_streams)
            .iter()
            .find(|ms| ms.r#type == Some(MediaStreamType::Audio))
    });
    let album_id = opt_str(&item.album_id).filter(|s| !s.is_empty());
    let album_tag = opt_str(&item.album_primary_image_tag);
    let album_name = opt_string(&item.album);
    let album_artist = opt_string(&item.album_artist);
    let album_artists = opt_slice(&item.album_artists);
    let artist_items = opt_slice(&item.artist_items);

    let album = (album_name.is_some() || album_id.is_some()).then(|| Album {
        album_id: album_id.map(str::to_string),
        album_name,
        album_artist: album_artist
            .clone()
            .or_else(|| album_artists.first().and_then(|a| opt_string(&a.name))),
        album_coverpath_high: album_id
            .and_then(|aid| album_tag.map(|t| build_image_url(base_url, aid, "Primary", 1000, Some(t))))
            .or_else(|| cover_high.clone()),
        album_coverpath_low: album_id
            .and_then(|aid| album_tag.map(|t| build_image_url(base_url, aid, "Primary", 300, Some(t))))
            .or_else(|| cover_low.clone()),
        year: opt_val(&item.production_year).map(|y| y.to_string()),
        extension: Some(PACKAGE_NAME.to_string()),
        ..Default::default()
    });

    let mut artists: Vec<Artist> = if !artist_items.is_empty() {
        artist_items.iter()
            .map(|a| Artist { artist_id: a.id.clone(), artist_name: opt_string(&a.name), extension: Some(PACKAGE_NAME.to_string()), ..Default::default() })
            .collect()
    } else if !album_artists.is_empty() {
        album_artists.iter()
            .map(|a| Artist { artist_id: a.id.clone(), artist_name: opt_string(&a.name), extension: Some(PACKAGE_NAME.to_string()), ..Default::default() })
            .collect()
    } else {
        opt_slice(&item.artists).iter()
            .map(|n| Artist { artist_name: Some(n.clone()), extension: Some(PACKAGE_NAME.to_string()), ..Default::default() })
            .collect()
    };
    if artists.is_empty() {
        if let Some(name) = album_artist {
            artists.push(Artist { artist_name: Some(name), extension: Some(PACKAGE_NAME.to_string()), ..Default::default() });
        }
    }

    let genre_items = opt_slice(&item.genre_items);
    let genre: Vec<Genre> = if !genre_items.is_empty() {
        genre_items.iter()
            .filter_map(|g| opt_string(&g.name).map(|name| Genre { genre_id: g.id.clone(), genre_name: Some(name), ..Default::default() }))
            .collect()
    } else {
        opt_slice(&item.genres).iter()
            .map(|n| Genre { genre_name: Some(n.clone()), ..Default::default() })
            .collect()
    };

    let ticks = opt_val(&item.run_time_ticks)
        .or_else(|| source.and_then(|s| opt_val(&s.run_time_ticks)))
        .and_then(|t| u64::try_from(t).ok());

    Song {
        song: Some(InnerSong {
            id: (!id.is_empty()).then(|| id.clone()),
            title: opt_string(&item.name),
            year: opt_val(&item.production_year).map(|y| y.to_string()),
            date: opt_string(&item.premiere_date),
            bitrate: audio.and_then(|s| opt_val(&s.bit_rate)).or_else(|| source.and_then(|s| opt_val(&s.bitrate))).map(|b| b as f64),
            codec: audio.and_then(|s| opt_string(&s.codec)),
            container: source.and_then(|s| opt_string(&s.container)).or_else(|| opt_string(&item.container)),
            sample_rate: audio.and_then(|s| opt_val(&s.sample_rate)).map(|r| r as f64),
            size: source.and_then(|s| opt_val(&s.size)).map(|sz| sz as f64),
            duration: map_duration(ticks),
            r#type: SongType::Url as i32,
            song_cover_path_high: cover_high,
            song_cover_path_low: cover_low,
            playback_url: (!id.is_empty()).then(|| PlaybackUrl {
                url: format!("extension://{PACKAGE_NAME}/{id}"),
                ..Default::default()
            }),
            track_no: opt_val(&item.index_number).map(|n| n as f64),
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }),
        album,
        artists,
        genre,
    }
}

pub fn map_album(base_url: &str, item: &BaseItemDto) -> Album {
    let (cover_high, cover_low) = pick_item_cover_urls(base_url, item);
    Album {
        album_id: item.id.clone(),
        album_name: opt_string(&item.name),
        album_artist: opt_string(&item.album_artist)
            .or_else(|| opt_slice(&item.album_artists).first().and_then(|a| opt_string(&a.name)))
            .or_else(|| opt_slice(&item.artists).first().cloned()),
        album_coverpath_high: cover_high,
        album_coverpath_low: cover_low,
        album_song_count: opt_val(&item.child_count).or_else(|| opt_val(&item.song_count)).unwrap_or(0) as f64,
        year: opt_val(&item.production_year).map(|y| y.to_string()),
        extension: Some(PACKAGE_NAME.to_string()),
    }
}

pub fn map_artist(base_url: &str, item: &BaseItemDto) -> Artist {
    let (cover_high, _) = pick_item_cover_urls(base_url, item);
    Artist {
        artist_id: item.id.clone(),
        artist_name: opt_string(&item.name),
        artist_coverpath: cover_high,
        artist_song_count: opt_val(&item.song_count).or_else(|| opt_val(&item.child_count)).unwrap_or(0) as f64,
        extension: Some(PACKAGE_NAME.to_string()),
        ..Default::default()
    }
}

pub fn map_playlist(base_url: &str, item: &BaseItemDto) -> Playlist {
    let (cover_high, _) = pick_item_cover_urls(base_url, item);
    Playlist {
        playlist_id: item.id.clone(),
        playlist_name: opt_string(&item.name).unwrap_or_default(),
        playlist_coverpath: cover_high,
        playlist_song_count: opt_val(&item.child_count).or_else(|| opt_val(&item.song_count)).unwrap_or(0) as f64,
        playlist_desc: opt_string(&item.overview),
        extension: Some(PACKAGE_NAME.to_string()),
        library_item: Some(false),
        ..Default::default()
    }
}

pub fn virtual_playlists() -> Vec<Playlist> {
    [
        (VIRTUAL_ALL_SONGS, "All Songs", "Every audio track in your library"),
        (VIRTUAL_FAVORITES, "Favorites", "Your favorited tracks"),
        (VIRTUAL_RECENTLY_ADDED, "Recently Added", "Newest additions to your library"),
        (VIRTUAL_MOST_PLAYED, "Most Played", "Your most frequently played tracks"),
    ]
    .into_iter()
    .map(|(id, name, desc)| Playlist {
        playlist_id: Some(id.to_string()),
        playlist_name: name.to_string(),
        playlist_desc: Some(desc.to_string()),
        extension: Some(PACKAGE_NAME.to_string()),
        library_item: Some(false),
        ..Default::default()
    })
    .collect()
}

pub fn map_lyrics(resp: &LyricDto) -> Option<Lyrics> {
    let raw_lines = resp.lyrics.as_deref()?;
    if raw_lines.is_empty() {
        return None;
    }
    let mut is_synced = false;
    let lines = raw_lines
        .iter()
        .map(|l| {
            let time_ms = match opt_val(&l.start) {
                Some(t) if t >= 0 => {
                    is_synced = true;
                    t / 10_000
                }
                _ => -1,
            };
            LyricLine {
                text: l.text.clone().unwrap_or_default(),
                time_ms,
            }
        })
        .collect();
    Some(Lyrics { lines, is_synced, offset: None })
}
