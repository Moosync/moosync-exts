use std::time::Duration;

use moosync_edk::{
    api::duration_to_proto,
    types::{Album, Artist, Duration as ProtoDuration, InnerSong, PlaybackUrl, Playlist, Song, SongType},
};
use serde_json::Value;

use super::models::ExtendTrack;

fn build_spotify_song(
    uri: String,
    title: String,
    duration: Option<ProtoDuration>,
    cover: Option<String>,
    album: Option<Album>,
    artists: Vec<Artist>,
) -> Song {
    Song {
        song: Some(InnerSong {
            id: Some(uri.clone()),
            title: Some(title),
            duration,
            r#type: SongType::Spotify as i32,
            url: Some(uri.clone()),
            song_cover_path_high: cover,
            playback_url: Some(PlaybackUrl {
                url: uri,
                ..Default::default()
            }),
            ..Default::default()
        }),
        album,
        artists,
        ..Default::default()
    }
}

fn first_cover_url(val: &Value) -> Option<String> {
    val["sources"]
        .as_array()
        .and_then(|arr| arr.last().or_else(|| arr.first()))
        .and_then(|item| item["url"].as_str())
        .map(ToString::to_string)
}

pub(super) fn parse_extend_track(track: ExtendTrack) -> Song {
    let uri = track
        .original_id
        .unwrap_or_else(|| format!("spotify:track:{}", track.id));
    let cover = track
        .album
        .as_ref()
        .and_then(|a| a.large_image_url.clone().or_else(|| a.image_url.clone()));
    let album = track.album.map(|a| Album {
        album_id: a.id,
        album_name: a.name,
        album_coverpath_high: a.large_image_url.or_else(|| a.image_url.clone()),
        album_coverpath_low: a.image_url,
        ..Default::default()
    });
    let artists = track
        .artists
        .into_iter()
        .map(|a| Artist {
            artist_id: a.id,
            artist_name: Some(a.name),
            ..Default::default()
        })
        .collect();
    let duration = track
        .duration
        .map(|ms| duration_to_proto(Duration::from_millis(ms)));

    build_spotify_song(uri, track.name, duration, cover, album, artists)
}

pub(super) fn parse_pathfinder_track(val: &Value) -> Option<Song> {
    let name = val["name"].as_str()?.to_string();
    let uri = val["uri"]
        .as_str()
        .map(ToString::to_string)
        .or_else(|| val["id"].as_str().map(|id| format!("spotify:track:{id}")))?;
    let duration_ms = val["duration"]["totalMilliseconds"]
        .as_u64()
        .or_else(|| val["trackDuration"]["totalMilliseconds"].as_u64())
        .unwrap_or(0);
    let cover = first_cover_url(&val["albumOfTrack"]["coverArt"]);
    let album = parse_pathfinder_album(&val["albumOfTrack"]);
    let artists = val["artists"]["items"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let artist_name = a["profile"]["name"].as_str()?.to_string();
                    let artist_id = a["uri"].as_str().map(ToString::to_string);
                    Some(Artist {
                        artist_id,
                        artist_name: Some(artist_name),
                        ..Default::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Some(build_spotify_song(
        uri,
        name,
        Some(duration_to_proto(Duration::from_millis(duration_ms))),
        cover,
        album,
        artists,
    ))
}

pub(super) fn parse_pathfinder_album(val: &Value) -> Option<Album> {
    let album_name = val["name"].as_str().map(ToString::to_string);
    let album_id = val["uri"].as_str().map(ToString::to_string);
    if album_name.is_none() && album_id.is_none() {
        return None;
    }
    let cover = first_cover_url(&val["coverArt"]);
    Some(Album {
        album_id,
        album_name,
        album_coverpath_high: cover.clone(),
        album_coverpath_low: cover,
        ..Default::default()
    })
}

pub(super) fn parse_pathfinder_artist(val: &Value) -> Option<Artist> {
    let artist_name = val["profile"]["name"].as_str()?.to_string();
    let artist_id = val["uri"].as_str().map(ToString::to_string);
    let cover = first_cover_url(&val["visuals"]["avatarImage"]);
    Some(Artist {
        artist_id,
        artist_name: Some(artist_name),
        artist_coverpath: cover,
        ..Default::default()
    })
}

pub(super) fn parse_pathfinder_playlist(val: &Value) -> Option<Playlist> {
    let playlist_name = val["name"].as_str()?.to_string();
    let playlist_id = val["uri"].as_str().map(ToString::to_string);
    let cover = first_cover_url(&val["images"]["items"][0]);
    Some(Playlist {
        playlist_id,
        playlist_name,
        playlist_coverpath: cover,
        ..Default::default()
    })
}
