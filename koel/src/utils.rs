use std::time::Duration as StdDuration;

use moosync_edk::{
    api::{duration_to_proto, parse_lrc},
    types::{Album, Artist, Duration, InnerSong, Lyrics, PlaybackUrl, Playlist},
    warn,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize)]
pub struct KoelSong {
    pub id: Option<String>,
    pub title: Option<String>,
    pub lyrics: Option<String>,
    pub album_id: Option<String>,
    pub album_name: Option<String>,
    pub album_cover: Option<String>,
    pub artist_id: Option<String>,
    pub artist_name: Option<String>,
    pub track: Option<u32>,
    pub length: Option<f64>,
    pub genre: Option<String>,
    pub year: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct KoelAlbum {
    pub id: Option<String>,
    pub name: Option<String>,
    pub artist_name: Option<String>,
    pub cover: Option<String>,
    pub year: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct KoelArtist {
    pub id: Option<String>,
    pub name: Option<String>,
    pub image: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct KoelPlaylist {
    pub id: Option<Value>,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct KoelSearchResponse {
    #[serde(default)]
    pub songs: Vec<KoelSong>,
    #[serde(default)]
    pub artists: Vec<KoelArtist>,
    #[serde(default)]
    pub albums: Vec<KoelAlbum>,
}

/// Extracts valid `KoelSong` objects from Koel v6/v7 `GET /api/overview` JSON tolerantly.
pub fn extract_overview_songs(value: &Value) -> Vec<KoelSong> {
    const OVERVIEW_KEYS: &[&str] = &[
        "most_played_songs",
        "recently_played_songs",
        "recently_played",
        "recently_added_songs",
    ];
    let mut songs = Vec::new();
    for key in OVERVIEW_KEYS {
        let Some(items) = value.get(*key).and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            if !item.is_object() {
                continue;
            }
            match serde_json::from_value::<KoelSong>(item.clone()) {
                Ok(song) if song.id.is_some() || song.title.is_some() => songs.push(song),
                Ok(_) => {}
                Err(err) => warn!("Skipping malformed Koel overview song in '{key}': {err}"),
            }
        }
    }
    songs
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum KoelPlaylistsResponse {
    Wrapped { playlists: Vec<KoelPlaylist> },
    Flat(Vec<KoelPlaylist>),
}

impl KoelPlaylistsResponse {
    pub fn into_vec(self) -> Vec<KoelPlaylist> {
        match self {
            Self::Wrapped { playlists } => playlists,
            Self::Flat(playlists) => playlists,
        }
    }
}

pub fn string_to_lyrics(s: &str) -> Option<Lyrics> {
    parse_lrc(s).ok().filter(|l| !l.lines.is_empty())
}

pub fn map_album(ka: KoelAlbum, fallback_id: Option<&str>) -> Album {
    Album {
        album_id: ka.id.or_else(|| fallback_id.map(ToString::to_string)),
        album_name: ka.name,
        album_artist: ka.artist_name,
        album_coverpath_high: ka.cover,
        year: ka.year.map(|v| v.to_string()),
        ..Default::default()
    }
}

pub fn map_artist(ka: KoelArtist, fallback_id: Option<&str>) -> Artist {
    Artist {
        artist_id: ka.id.or_else(|| fallback_id.map(ToString::to_string)),
        artist_name: ka.name,
        artist_coverpath: ka.image,
        ..Default::default()
    }
}

pub fn map_playlist(pl: KoelPlaylist, fallback_id: Option<&str>) -> Playlist {
    Playlist {
        playlist_id: pl
            .id
            .map(|v| v.to_string().replace('"', ""))
            .or_else(|| fallback_id.map(ToString::to_string)),
        playlist_name: pl.name.unwrap_or_default(),
        extension: Some("koel".to_string()),
        library_item: Some(true),
        ..Default::default()
    }
}

pub fn map_inner_song(ks: &KoelSong) -> InnerSong {
    InnerSong {
        id: ks.id.clone(),
        title: ks.title.clone(),
        lyrics: ks.lyrics.as_deref().and_then(string_to_lyrics),
        duration: f64_to_duration(ks.length),
        track_no: ks.track.map(|t| t as f64),
        year: ks.year.as_ref().map(ToString::to_string),
        song_cover_path_high: ks.album_cover.clone(),
        playback_url: ks.id.as_ref().map(|id| PlaybackUrl {
            url: format!("extension://app.moosync.koel/{id}"),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn f64_to_duration(secs: Option<f64>) -> Option<Duration> {
    secs.map(|s| duration_to_proto(StdDuration::from_secs_f64(s.max(0.0))))
}
