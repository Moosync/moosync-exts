//! Mappers from `tidalrs` types to Moosync Protobuf models.

use std::time::Duration;

use moosync_edk::{
    api::duration_to_proto,
    types::{Album, Artist, InnerSong, Playlist, Song, SongType},
};
use tidalrs::{Album as TidalAlbum, Artist as TidalArtist, Playlist as TidalPlaylist, Track as TidalTrack};

use crate::matching::{
    PACKAGE_NAME, format_album_id, format_artist_id, format_playlist_id, format_track_id,
};

pub const VIRTUAL_FAVORITE_TRACKS_ID: &str = "virtual:favorite_tracks";

pub fn image_uuid_url(uuid: &str, width: u16, height: u16) -> String {
    let path = uuid.replace('-', "/");
    format!("https://resources.tidal.com/images/{path}/{width}x{height}.jpg")
}

pub fn tidal_track_to_song(track: &TidalTrack, date_added: i64) -> Song {
    let cover_high = track
        .album
        .cover
        .as_deref()
        .map(|uuid| image_uuid_url(uuid, 1280, 1280));
    let cover_low = track
        .album
        .cover
        .as_deref()
        .map(|uuid| image_uuid_url(uuid, 320, 320));
    let primary_artist = track.artists.first().map(|a| a.name.clone());
    let title = match track.version.as_deref().filter(|v| !v.trim().is_empty()) {
        Some(ver) => format!("{} ({ver})", track.title),
        None => track.title.clone(),
    };

    Song {
        song: Some(InnerSong {
            id: Some(format_track_id(track.id)),
            title: Some(title),
            duration: Some(duration_to_proto(Duration::from_secs(u64::from(
                track.duration,
            )))),
            song_cover_path_high: cover_high.clone(),
            song_cover_path_low: cover_low.clone(),
            r#type: SongType::Url as i32,
            url: track
                .url
                .clone()
                .or_else(|| Some(format!("https://tidal.com/browse/track/{}", track.id))),
            track_no: Some(f64::from(track.track_number)),
            date_added: Some(date_added),
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }),
        album: Some(Album {
            album_id: Some(format_album_id(track.album.id)),
            album_name: Some(track.album.title.clone()),
            album_artist: primary_artist,
            album_coverpath_high: cover_high,
            album_coverpath_low: cover_low,
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }),
        artists: track
            .artists
            .iter()
            .map(|a| Artist {
                artist_id: Some(format_artist_id(a.id)),
                artist_name: Some(a.name.clone()),
                artist_coverpath: a.picture_url(750, 750),
                extension: Some(PACKAGE_NAME.to_string()),
                ..Default::default()
            })
            .collect(),
        genre: Vec::new(),
    }
}

pub fn tidal_album_to_album(album: &TidalAlbum) -> Album {
    Album {
        album_id: Some(format_album_id(album.id)),
        album_name: Some(album.title.clone()),
        album_artist: album.artists.first().map(|a| a.name.clone()),
        album_coverpath_high: album.cover_url(1280, 1280),
        album_coverpath_low: album.cover_url(320, 320),
        album_song_count: f64::from(album.number_of_tracks),
        year: album
            .release_date
            .as_deref()
            .and_then(|d| d.get(..4))
            .map(ToOwned::to_owned),
        extension: Some(PACKAGE_NAME.to_string()),
    }
}

pub fn tidal_artist_to_artist(artist: &TidalArtist) -> Artist {
    Artist {
        artist_id: Some(format_artist_id(artist.id)),
        artist_name: Some(artist.name.clone()),
        artist_coverpath: artist.picture_url(750, 750),
        extension: Some(PACKAGE_NAME.to_string()),
        ..Default::default()
    }
}

pub fn tidal_playlist_to_playlist(playlist: &TidalPlaylist) -> Playlist {
    let cover = playlist
        .square_image_url(1080)
        .or_else(|| playlist.image_url(1080, 1080))
        .or_else(|| playlist.custom_image_url.clone());
    Playlist {
        playlist_id: Some(format_playlist_id(&playlist.uuid)),
        playlist_name: playlist.title.clone(),
        playlist_coverpath: cover,
        playlist_song_count: f64::from(playlist.number_of_tracks),
        playlist_desc: (!playlist.description.is_empty()).then(|| playlist.description.clone()),
        playlist_path: playlist.url.clone(),
        extension: Some(PACKAGE_NAME.to_string()),
        library_item: Some(true),
        ..Default::default()
    }
}

pub fn virtual_favorite_tracks_playlist(count: usize) -> Playlist {
    Playlist {
        playlist_id: Some(VIRTUAL_FAVORITE_TRACKS_ID.to_string()),
        playlist_name: "TIDAL Favorite Tracks".to_string(),
        playlist_desc: Some("Tracks saved to your TIDAL Favorites".to_string()),
        playlist_song_count: count as f64,
        extension: Some(PACKAGE_NAME.to_string()),
        library_item: Some(true),
        ..Default::default()
    }
}
