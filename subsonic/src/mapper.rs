use std::time::Duration;

use moosync_edk::{
    api::{duration_to_proto, parse_lrc},
    types::{
        Album, Artist, Genre, InnerSong, LyricLine, Lyrics, PlaybackUrl, Playlist, Song, SongType,
    },
};
use opensubsonic::data::{
    AlbumId3, ArtistId3, Child, Lyrics as ClassicLyrics, Playlist as SubsonicPlaylist,
    StructuredLyrics,
};

use crate::matching::{
    EXT_URL_PREFIX, PACKAGE_NAME, is_exact_track_match, is_subsonic_identifier,
    strip_package_prefix,
};

pub const COVER_SIZE_HIGH: i32 = 1000;
pub const COVER_SIZE_LOW: i32 = 300;

pub fn is_subsonic_song(song: &Song) -> bool {
    let Some(inner) = song.song.as_ref() else {
        return false;
    };
    if inner.extension.as_deref() == Some(PACKAGE_NAME) {
        return true;
    }
    if inner.id.as_deref().is_some_and(is_subsonic_identifier) {
        return true;
    }
    inner
        .playback_url
        .as_ref()
        .is_some_and(|p| is_subsonic_identifier(&p.url))
}

pub fn song_raw_id(song: &Song) -> Option<String> {
    let inner = song.song.as_ref()?;
    if let Some(id) = inner.id.as_deref().filter(|s| !s.is_empty()) {
        return Some(strip_package_prefix(id).to_owned());
    }
    inner
        .playback_url
        .as_ref()
        .map(|p| strip_package_prefix(&p.url))
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

pub fn is_exact_song_match(query_song: &Song, candidate: &Child) -> bool {
    let Some(inner) = query_song.song.as_ref() else {
        return false;
    };
    let Some(query_title) = inner.title.as_deref() else {
        return false;
    };
    let query_artists: Vec<&str> = query_song
        .artists
        .iter()
        .filter_map(|artist| artist.artist_name.as_deref())
        .collect();
    let query_duration = inner.duration.as_ref().map(|d| d.seconds);

    let candidate_artists: Vec<&str> = candidate
        .artists
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|artist| artist.name.as_str())
        .collect();

    is_exact_track_match(
        query_title,
        &query_artists,
        query_duration,
        &candidate.title,
        candidate.artist.as_deref(),
        &candidate_artists,
        candidate.duration,
    )
}

pub fn map_song(
    child: &Child,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Song {
    let cover_high = child
        .cover_art
        .as_deref()
        .and_then(|id| cover_url_fn(id, Some(COVER_SIZE_HIGH)));
    let cover_low = child
        .cover_art
        .as_deref()
        .and_then(|id| cover_url_fn(id, Some(COVER_SIZE_LOW)));

    let duration = child
        .duration
        .filter(|secs| *secs >= 0)
        .map(|secs| duration_to_proto(Duration::from_secs(secs as u64)));

    let artists = map_child_artists(child);
    let genre = map_child_genres(child);

    let album = if child.album.is_some() || child.album_id.is_some() {
        Some(Album {
            album_id: child.album_id.clone(),
            album_name: child.album.clone(),
            album_artist: child
                .album_artists
                .as_ref()
                .and_then(|list| list.first())
                .map(|artist| artist.name.clone())
                .or_else(|| child.artist.clone()),
            album_coverpath_high: cover_high.clone(),
            album_coverpath_low: cover_low.clone(),
            year: child.year.map(|y| y.to_string()),
            extension: Some(PACKAGE_NAME.to_owned()),
            ..Default::default()
        })
    } else {
        None
    };

    Song {
        song: Some(InnerSong {
            id: Some(child.id.clone()),
            title: Some(child.title.clone()),
            date: child.created.clone(),
            year: child.year.map(|y| y.to_string()),
            bitrate: child.bit_rate.map(|b| f64::from(b)),
            codec: child.suffix.clone(),
            size: child.size.map(|s| s as f64),
            sample_rate: child.sampling_rate.map(f64::from),
            duration,
            track_no: child.track.map(f64::from),
            r#type: SongType::Url as i32,
            song_cover_path_high: cover_high,
            song_cover_path_low: cover_low,
            playback_url: Some(PlaybackUrl {
                url: format!("{EXT_URL_PREFIX}{}", child.id),
                ..Default::default()
            }),
            extension: Some(PACKAGE_NAME.to_owned()),
            ..Default::default()
        }),
        album,
        artists,
        genre,
    }
}

fn map_child_artists(child: &Child) -> Vec<Artist> {
    if let Some(multi) = child.artists.as_ref().filter(|list| !list.is_empty()) {
        return multi
            .iter()
            .map(|artist| Artist {
                artist_id: Some(artist.id.clone()),
                artist_name: Some(artist.name.clone()),
                extension: Some(PACKAGE_NAME.to_owned()),
                ..Default::default()
            })
            .collect();
    }
    if child.artist.is_some() || child.artist_id.is_some() {
        return vec![Artist {
            artist_id: child.artist_id.clone(),
            artist_name: child.artist.clone(),
            extension: Some(PACKAGE_NAME.to_owned()),
            ..Default::default()
        }];
    }
    Vec::new()
}

fn map_child_genres(child: &Child) -> Vec<Genre> {
    if let Some(multi) = child.genres.as_ref().filter(|list| !list.is_empty()) {
        return multi
            .iter()
            .filter(|g| !g.name.trim().is_empty())
            .map(|g| Genre {
                genre_name: Some(g.name.clone()),
                ..Default::default()
            })
            .collect();
    }
    if let Some(name) = child.genre.as_ref().filter(|g| !g.trim().is_empty()) {
        return vec![Genre {
            genre_name: Some(name.clone()),
            ..Default::default()
        }];
    }
    Vec::new()
}

pub fn map_album(
    album: &AlbumId3,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Album {
    let cover_high = album
        .cover_art
        .as_deref()
        .and_then(|id| cover_url_fn(id, Some(COVER_SIZE_HIGH)));
    let cover_low = album
        .cover_art
        .as_deref()
        .and_then(|id| cover_url_fn(id, Some(COVER_SIZE_LOW)));

    Album {
        album_id: Some(album.id.clone()),
        album_name: Some(album.name.clone()),
        album_artist: album.artist.clone().or_else(|| album.display_artist.clone()),
        album_coverpath_high: cover_high,
        album_coverpath_low: cover_low,
        album_song_count: album.song_count.unwrap_or(0) as f64,
        year: album.year.map(|y| y.to_string()),
        extension: Some(PACKAGE_NAME.to_owned()),
    }
}

pub fn map_artist(
    artist: &ArtistId3,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Artist {
    let cover = artist
        .cover_art
        .as_deref()
        .and_then(|id| cover_url_fn(id, Some(COVER_SIZE_HIGH)))
        .or_else(|| artist.artist_image_url.clone());

    Artist {
        artist_id: Some(artist.id.clone()),
        artist_mbid: artist.music_brainz_id.clone(),
        artist_name: Some(artist.name.clone()),
        artist_coverpath: cover,
        extension: Some(PACKAGE_NAME.to_owned()),
        ..Default::default()
    }
}

pub fn map_playlist(
    playlist: &SubsonicPlaylist,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Playlist {
    let cover = playlist
        .cover_art
        .as_deref()
        .and_then(|id| cover_url_fn(id, Some(COVER_SIZE_HIGH)));

    Playlist {
        playlist_id: Some(playlist.id.clone()),
        playlist_name: playlist.name.clone(),
        playlist_coverpath: cover,
        playlist_song_count: playlist.song_count.unwrap_or(0) as f64,
        playlist_desc: playlist.comment.clone(),
        extension: Some(PACKAGE_NAME.to_owned()),
        library_item: Some(true),
        ..Default::default()
    }
}

pub fn map_structured_lyrics(list: &[StructuredLyrics]) -> Option<Lyrics> {
    if list.is_empty() {
        return None;
    }

    let chosen = list
        .iter()
        .find(|entry| entry.synced && !entry.line.is_empty())
        .or_else(|| list.iter().find(|entry| !entry.line.is_empty()))?;

    let lines: Vec<LyricLine> = chosen
        .line
        .iter()
        .map(|line| LyricLine {
            text: line.value.clone(),
            time_ms: if chosen.synced {
                line.start.unwrap_or(0.0).round() as i64
            } else {
                0
            },
        })
        .collect();

    if lines.is_empty() {
        return None;
    }

    let offset = chosen
        .offset
        .filter(|ms| *ms >= 0.0)
        .map(|ms| duration_to_proto(Duration::from_millis(ms.round() as u64)));

    Some(Lyrics {
        lines,
        is_synced: chosen.synced,
        offset,
    })
}

pub fn map_classic_lyrics(classic: &ClassicLyrics) -> Option<Lyrics> {
    let raw = classic.value.as_deref()?.trim();
    if raw.is_empty() {
        return None;
    }
    parse_lrc(raw).ok().filter(|lyrics| !lyrics.lines.is_empty())
}
