use std::time::Duration;

use moosync_edk::{
    api::duration_to_proto,
    types::{Album, Artist, Genre, InnerSong, Playlist, Song, SongType},
};

use crate::models::{
    ScPlaylist, ScTrack, ScUser, effective_duration_ms, resolve_artist_name, upgrade_artwork_url,
};

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn extract_year(date: Option<&str>) -> Option<String> {
    let trimmed = date?.trim();
    if trimmed.len() >= 4 && trimmed[..4].bytes().all(|b| b.is_ascii_digit()) {
        return Some(trimmed[..4].to_string());
    }
    None
}

pub fn sc_user_to_artist(user: &ScUser) -> Option<Artist> {
    let name = resolve_artist_name(user)?;
    let cover = non_empty(user.avatar_url.as_deref());
    Some(Artist {
        artist_id: Some(user.id.to_string()),
        artist_name: Some(name),
        artist_coverpath: cover,
        artist_song_count: user.track_count as f64,
        ..Default::default()
    })
}

pub fn sc_track_to_song(track: &ScTrack, prefer_full_duration: bool, date_added: i64) -> Song {
    let duration_ms = effective_duration_ms(track, prefer_full_duration);
    let user_avatar = track
        .user
        .as_ref()
        .and_then(|u| non_empty(u.avatar_url.as_deref()));
    let cover_low = non_empty(track.artwork_url.as_deref()).or(user_avatar);
    let cover_high = cover_low.as_deref().map(upgrade_artwork_url);

    let artists = track
        .user
        .as_ref()
        .and_then(sc_user_to_artist)
        .into_iter()
        .collect();

    let genre = non_empty(track.genre.as_deref())
        .map(|name| Genre {
            genre_id: Some(name.to_lowercase()),
            genre_name: Some(name),
            ..Default::default()
        })
        .into_iter()
        .collect();

    Song {
        song: Some(InnerSong {
            id: Some(track.id.to_string()),
            title: Some(track.title.clone()),
            date: non_empty(track.display_date.as_deref()),
            duration: Some(duration_to_proto(Duration::from_millis(duration_ms))),
            r#type: SongType::Url.into(),
            url: non_empty(track.permalink_url.as_deref()),
            song_cover_path_high: cover_high,
            song_cover_path_low: cover_low,
            date_added: Some(date_added),
            ..Default::default()
        }),
        album: None,
        artists,
        genre,
    }
}

fn playlist_cover(playlist: &ScPlaylist) -> (Option<String>, Option<String>) {
    let first_track_art = playlist
        .tracks
        .iter()
        .find_map(|t| non_empty(t.artwork_url.as_deref()));
    let user_avatar = playlist
        .user
        .as_ref()
        .and_then(|u| non_empty(u.avatar_url.as_deref()));
    let cover_low = non_empty(playlist.artwork_url.as_deref())
        .or(first_track_art)
        .or(user_avatar);
    let cover_high = cover_low.as_deref().map(upgrade_artwork_url);
    (cover_high, cover_low)
}

pub fn sc_playlist_to_album(playlist: &ScPlaylist) -> Album {
    let (cover_high, cover_low) = playlist_cover(playlist);
    let album_artist = playlist.user.as_ref().and_then(resolve_artist_name);
    let year = extract_year(playlist.display_date.as_deref())
        .or_else(|| extract_year(playlist.published_at.as_deref()));
    Album {
        album_id: Some(playlist.id.to_string()),
        album_name: Some(playlist.title.clone()),
        album_artist,
        album_coverpath_high: cover_high,
        album_coverpath_low: cover_low,
        album_song_count: playlist.track_count as f64,
        year,
        ..Default::default()
    }
}

pub fn sc_playlist_to_playlist(playlist: &ScPlaylist) -> Playlist {
    let (_, cover_low) = playlist_cover(playlist);
    Playlist {
        playlist_id: Some(playlist.id.to_string()),
        playlist_name: playlist.title.clone(),
        playlist_coverpath: cover_low,
        playlist_song_count: playlist.track_count as f64,
        playlist_desc: non_empty(playlist.description.as_deref()),
        ..Default::default()
    }
}
