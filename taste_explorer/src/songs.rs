use std::time::Duration;

use crate::engine::features::TrackMetadata;
use songs_proto::{
    duration_proto::google::protobuf::Duration as ProtoDuration,
    moosync::types::{Album, Artist, Genre, InnerSong, Song, SongType},
};

pub fn parse_seed_songs(raw_input: &str, library_tracks: &[TrackMetadata]) -> Vec<TrackMetadata> {
    let mut seeds = Vec::new();
    for entry in raw_input.split([',', '\n']) {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lowered = trimmed.to_ascii_lowercase();
        if let Some(matched) = library_tracks.iter().find(|track| {
            track.title.to_ascii_lowercase().contains(&lowered)
                || lowered.contains(&track.title.to_ascii_lowercase())
        }) {
            seeds.push(matched.clone());
            continue;
        }
        let (title, artist) = if let Some((left, right)) = trimmed.split_once(" - ") {
            (left.trim().to_string(), right.trim().to_string())
        } else {
            (trimmed.to_string(), String::new())
        };
        seeds.push(TrackMetadata {
            id: format!("seed::{lowered}"),
            title,
            artists: if artist.is_empty() {
                Vec::new()
            } else {
                vec![artist]
            },
            album: None,
            genres: Vec::new(),
            tags: Vec::new(),
            year: None,
            duration_secs: None,
            language: None,
            recording_mbid: None,
            artist_mbid: None,
            acoustic: None,
            collaborative_score: 0.9,
            is_local: false,
            local_path: None,
            cover_url: None,
        });
    }
    seeds
}

pub fn song_to_metadata(song: &Song) -> TrackMetadata {
    let inner = song.song.as_ref();
    let title = inner
        .and_then(|s| s.title.as_deref())
        .unwrap_or("Unknown Title")
        .to_string();
    let artists: Vec<String> = song
        .artists
        .iter()
        .filter_map(|artist| artist.artist_name.clone())
        .collect();
    let id = inner
        .and_then(|s| s.id.clone())
        .unwrap_or_else(|| format!("local::{}::{}", artists.join(","), title));
    let genres: Vec<String> = song
        .genre
        .iter()
        .filter_map(|genre| genre.genre_name.clone())
        .collect();
    let year = inner
        .and_then(|s| s.year.as_deref().or(s.date.as_deref()))
        .and_then(|text| text.get(0..4))
        .and_then(|prefix| prefix.parse::<i32>().ok());
    let duration_secs = inner
        .and_then(|s| s.duration.as_ref())
        .map(|duration| duration.seconds as f64 + (duration.nanos as f64) / 1_000_000_000.0);
    let local_path = inner.and_then(|s| s.path.clone());
    let is_local = local_path
        .as_deref()
        .is_some_and(|path| !path.trim().is_empty())
        && inner
            .map(|s| s.r#type == SongType::Local as i32)
            .unwrap_or(false);
    let cover_url = inner
        .and_then(|s| {
            s.song_cover_path_high
                .clone()
                .filter(|path| !path.trim().is_empty())
                .or_else(|| {
                    s.song_cover_path_low
                        .clone()
                        .filter(|path| !path.trim().is_empty())
                })
        })
        .or_else(|| {
            song.album.as_ref().and_then(|album| {
                album
                    .album_coverpath_high
                    .clone()
                    .filter(|path| !path.trim().is_empty())
                    .or_else(|| {
                        album
                            .album_coverpath_low
                            .clone()
                            .filter(|path| !path.trim().is_empty())
                    })
            })
        });

    TrackMetadata {
        id,
        title,
        artists,
        album: song
            .album
            .as_ref()
            .and_then(|album| album.album_name.clone()),
        genres,
        tags: Vec::new(),
        year,
        duration_secs,
        language: None,
        recording_mbid: None,
        artist_mbid: song
            .artists
            .first()
            .and_then(|artist| artist.artist_mbid.clone()),
        acoustic: None,
        collaborative_score: 0.5,
        is_local,
        local_path,
        cover_url,
    }
}

pub fn metadata_to_song(track: &TrackMetadata) -> Song {
    let duration = track
        .duration_secs
        .and_then(|seconds| Duration::try_from_secs_f64(seconds.max(0.0)).ok())
        .map(|value| ProtoDuration {
            seconds: value.as_secs() as i64,
            nanos: value.subsec_nanos() as i32,
        });
    let song_type = if track.is_local {
        SongType::Local as i32
    } else {
        SongType::Url as i32
    };

    Song {
        song: Some(InnerSong {
            id: Some(track.id.clone()),
            title: Some(track.title.clone()),
            path: track.local_path.clone(),
            year: track.year.map(|year| year.to_string()),
            duration,
            r#type: song_type,
            song_cover_path_high: track.cover_url.clone(),
            song_cover_path_low: track.cover_url.clone(),
            extension: None,
            playback_url: None,
            ..Default::default()
        }),
        album: track.album.as_ref().map(|album_name| Album {
            album_name: Some(album_name.clone()),
            album_artist: track.artists.first().cloned(),
            album_coverpath_high: track.cover_url.clone(),
            album_coverpath_low: track.cover_url.clone(),
            ..Default::default()
        }),
        artists: track
            .artists
            .iter()
            .enumerate()
            .map(|(index, artist_name)| Artist {
                artist_name: Some(artist_name.clone()),
                artist_coverpath: track.cover_url.clone(),
                artist_mbid: if index == 0 {
                    track.artist_mbid.clone()
                } else {
                    None
                },
                ..Default::default()
            })
            .collect(),
        genre: track
            .genres
            .iter()
            .map(|genre_name| Genre {
                genre_name: Some(genre_name.clone()),
                ..Default::default()
            })
            .collect(),
    }
}
