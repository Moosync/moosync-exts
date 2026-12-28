use std::collections::HashMap;
use std::time::Duration;

use moosync_edk::{
    api::duration_to_proto,
    types::{Album, Artist, InnerSong, PlaybackUrl, Playlist, Song, SongType},
};
use rspotify::model::{
    FullAlbum, FullArtist, FullPlaylist, FullTrack, Image, SimplifiedAlbum, SimplifiedArtist,
    SimplifiedPlaylist, SimplifiedTrack, Type,
};

pub(crate) fn parse_playlist(playlist: SimplifiedPlaylist) -> Playlist {
    Playlist {
        playlist_id: Some(playlist.id.to_string()),
        playlist_name: playlist.name,
        playlist_coverpath: playlist.images.first().map(|i| i.url.clone()),
        playlist_song_count: playlist.tracks.total as f64,
        extension: Some("spotify".to_string()),
        ..Default::default()
    }
}

pub(crate) fn parse_full_playlist(playlist: FullPlaylist) -> Playlist {
    Playlist {
        playlist_id: Some(playlist.id.to_string()),
        playlist_name: playlist.name,
        playlist_coverpath: playlist.images.first().map(|i| i.url.clone()),
        playlist_song_count: playlist.tracks.total as f64,
        playlist_desc: playlist.description,
        extension: Some("spotify".to_string()),
        ..Default::default()
    }
}

pub(crate) fn parse_full_artist(artist: FullArtist) -> Artist {
    Artist {
        artist_id: Some(artist.id.to_string()),
        artist_name: Some(artist.name),
        artist_coverpath: artist.images.first().map(|im| im.url.clone()),
        ..Default::default()
    }
}

pub(crate) fn parse_artist(artist: SimplifiedArtist, images: Option<Vec<Image>>) -> Artist {
    Artist {
        artist_id: Some(artist.id.map(|id| id.to_string()).unwrap_or_default()),
        artist_name: Some(artist.name),
        artist_coverpath: images.and_then(|i| i.first().map(|im| im.url.clone())),
        ..Default::default()
    }
}

pub(crate) fn parse_album(album: SimplifiedAlbum) -> Album {
    Album {
        album_id: Some(album.id.map(|id| id.to_string()).unwrap_or_default()),
        album_name: Some(album.name),
        album_artist: album.artists.first().map(|a| a.name.clone()),
        album_coverpath_high: album.images.first().map(|i| i.url.clone()),
        album_coverpath_low: album.images.last().map(|i| i.url.clone()),
        ..Default::default()
    }
}

pub(crate) fn parse_track(item: FullTrack) -> Song {
    let id = item.id.map(|i| i.to_string()).unwrap_or_default();
    let cover = item.album.images.first().map(|i| i.url.clone());
    let album = item.album.id.is_some().then(|| parse_album(item.album));
    Song {
        song: Some(InnerSong {
            id: Some(id.clone()),
            title: Some(item.name),
            duration: Some(duration_to_proto(
                item.duration.to_std().unwrap_or(Duration::from_secs(0)),
            )),
            r#type: SongType::Spotify as i32,
            url: Some(id.clone()),
            song_cover_path_high: cover,
            playback_url: Some(PlaybackUrl {
                url: id,
                ..Default::default()
            }),
            track_no: Some(item.disc_number as f64),
            ..Default::default()
        }),
        album,
        artists: item
            .artists
            .into_iter()
            .map(|a| parse_artist(a, None))
            .collect(),
        ..Default::default()
    }
}

pub(crate) fn get_full_track_from_simplified(track: SimplifiedTrack) -> FullTrack {
    FullTrack {
        album: track.album.unwrap_or_default(),
        artists: track.artists,
        available_markets: track.available_markets.unwrap_or_default(),
        disc_number: track.disc_number,
        duration: track.duration,
        explicit: track.explicit,
        external_ids: HashMap::new(),
        external_urls: track.external_urls,
        href: track.href,
        id: track.id,
        is_local: track.is_local,
        is_playable: track.is_playable,
        linked_from: track.linked_from,
        restrictions: track.restrictions,
        name: track.name,
        popularity: 0,
        preview_url: track.preview_url,
        track_number: track.track_number,
        r#type: Type::Track,
    }
}

pub(crate) fn simplify_full_album(album: FullAlbum) -> SimplifiedAlbum {
    let album_type = format!("{:?}", album.album_type).to_lowercase();
    SimplifiedAlbum {
        album_group: None,
        album_type: Some(album_type),
        artists: album.artists,
        available_markets: album.available_markets.unwrap_or_default(),
        external_urls: album.external_urls,
        href: Some(album.href),
        id: Some(album.id),
        images: album.images,
        name: album.name,
        release_date: Some(album.release_date),
        release_date_precision: None,
        restrictions: None,
    }
}
