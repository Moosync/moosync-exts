//! Mappers converting OpenSubsonic API models into Moosync protobuf types.

use std::time::Duration;

use moosync_edk::{
    api::{duration_to_proto, parse_lrc},
    types::{
        Album, Artist, Genre, InnerSong, LyricLine, Lyrics, PlaybackUrl, Playlist, Song, SongType,
    },
};
use opensubsonic::data::{
    AlbumId3, AlbumWithSongsId3, ArtistId3, ArtistWithAlbumsId3, Child, Lyrics as ClassicLyrics,
    Playlist as SubsonicPlaylist, PlaylistWithSongs, StructuredLyrics,
};

use crate::matching::{
    EXT_URL_PREFIX, PACKAGE_NAME, is_exact_track_match, is_subsonic_identifier,
    strip_package_prefix,
};

pub const COVER_SIZE_HIGH: i32 = 1000;
pub const COVER_SIZE_LOW: i32 = 300;

/// Returns `true` when `song` originates from this Subsonic extension.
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

/// Extracts the raw Subsonic song ID from a song's `id` or `playback_url`.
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

/// Returns `true` when a Subsonic `candidate` exactly matches `query_song`.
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
        inner.duration.as_ref().map(|d| d.seconds),
        &candidate.title,
        candidate.artist.as_deref(),
        &candidate_artists,
        candidate.duration,
    )
}

/// Maps a Subsonic `Child` track into a Moosync `Song` using `cover_url_fn`.
///
/// # Examples
/// ```ignore
/// let song = map_song(&child, &|id, size| session.cover_art_url(id, size));
/// ```
pub fn map_song(
    child: &Child,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Song {
    let (cover_high, cover_low) = resolve_cover_pair(child.cover_art.as_deref(), cover_url_fn);
    let duration = child
        .duration
        .filter(|secs| *secs >= 0)
        .map(|secs| duration_to_proto(Duration::from_secs(secs as u64)));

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
            bitrate: child.bit_rate.map(f64::from),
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
        artists: map_child_artists(child),
        genre: map_child_genres(child),
    }
}

/// Maps a Subsonic `AlbumId3` into a Moosync `Album` using `cover_url_fn`.
pub fn map_album(
    album: &AlbumId3,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Album {
    let (cover_high, cover_low) = resolve_cover_pair(album.cover_art.as_deref(), cover_url_fn);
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

/// Maps a Subsonic `ArtistId3` into a Moosync `Artist` using `cover_url_fn`.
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

/// Maps a Subsonic playlist into a Moosync `Playlist` using `cover_url_fn`.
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

/// Maps a Subsonic `AlbumWithSongsId3` into a Moosync `Album`.
pub fn map_album_with_songs(
    album: &AlbumWithSongsId3,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Album {
    let (cover_high, cover_low) = resolve_cover_pair(album.cover_art.as_deref(), cover_url_fn);
    Album {
        album_id: Some(album.id.clone()),
        album_name: Some(album.name.clone()),
        album_artist: album.artist.clone(),
        album_coverpath_high: cover_high,
        album_coverpath_low: cover_low,
        album_song_count: album.song_count.unwrap_or(0) as f64,
        year: album.year.map(|y| y.to_string()),
        extension: Some(PACKAGE_NAME.to_owned()),
    }
}

/// Maps a Subsonic `ArtistWithAlbumsId3` into a Moosync `Artist`.
pub fn map_artist_with_albums(
    artist: &ArtistWithAlbumsId3,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> Artist {
    let cover = artist
        .artist_image_url
        .clone()
        .filter(|url| !url.trim().is_empty())
        .or_else(|| {
            artist
                .cover_art
                .as_deref()
                .and_then(|id| cover_url_fn(id, Some(COVER_SIZE_HIGH)))
        });
    Artist {
        artist_id: Some(artist.id.clone()),
        artist_mbid: artist.music_brainz_id.clone(),
        artist_name: Some(artist.name.clone()),
        artist_coverpath: cover,
        extension: Some(PACKAGE_NAME.to_owned()),
        ..Default::default()
    }
}

/// Maps a Subsonic `PlaylistWithSongs` into a Moosync `Playlist`.
pub fn map_playlist_with_songs(
    playlist: &PlaylistWithSongs,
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

/// Converts OpenSubsonic structured lyrics into Moosync `Lyrics`, preferring synced entries.
pub fn map_structured_lyrics(list: &[StructuredLyrics]) -> Option<Lyrics> {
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

/// Parses classic Subsonic lyrics text (plain or LRC) into Moosync `Lyrics`.
pub fn map_classic_lyrics(classic: &ClassicLyrics) -> Option<Lyrics> {
    let raw = classic.value.as_deref()?.trim();
    if raw.is_empty() {
        return None;
    }
    parse_lrc(raw).ok().filter(|lyrics| !lyrics.lines.is_empty())
}

/// Resolves high- and low-resolution cover art URLs for an optional Subsonic cover ID.
fn resolve_cover_pair(
    cover_art: Option<&str>,
    cover_url_fn: &impl Fn(&str, Option<i32>) -> Option<String>,
) -> (Option<String>, Option<String>) {
    let Some(id) = cover_art else {
        return (None, None);
    };
    (
        cover_url_fn(id, Some(COVER_SIZE_HIGH)),
        cover_url_fn(id, Some(COVER_SIZE_LOW)),
    )
}

/// Maps OpenSubsonic multi-artists when available, falling back to single artist fields.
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

/// Maps OpenSubsonic multi-genres when available, falling back to the single `genre` field.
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
