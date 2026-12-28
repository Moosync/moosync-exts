//! Mappers from `bandcamp` crate types to Moosync Protobuf models.

use std::time::Duration;

use bandcamp::{
    Album as BcAlbum, AlbumTrack as BcTrack, AlbumType, Artist as BcArtist, ImageResolution,
    SearchResultItem, SearchResultItemAlbum, SearchResultItemArtist, SearchResultItemTrack,
};
use moosync_edk::{
    api::duration_to_proto,
    types::{Album, Artist, Genre, InnerSong, PlaybackUrl, Playlist, Song, SongType},
};

use crate::matching::{PACKAGE_NAME, format_album_id, format_artist_id, format_track_id};

pub const VIRTUAL_COLLECTION_ID: &str = "virtual:collection";
pub const VIRTUAL_WISHLIST_ID: &str = "virtual:wishlist";
pub const VIRTUAL_FOLLOWING_ID: &str = "virtual:following";

pub fn art_id_url(art_id: u64, size_code: u8) -> String {
    format!("https://f4.bcbits.com/img/a{art_id}_{size_code}.jpg")
}

pub fn image_id_url(image_id: u64, size_code: u8) -> String {
    format!("https://f4.bcbits.com/img/{image_id}_{size_code}.jpg")
}

pub fn bc_album_cover_high(album: &BcAlbum) -> Option<String> {
    album.image.get_with_resolution(ImageResolution::Px1200)
}

pub fn bc_album_cover_low(album: &BcAlbum) -> Option<String> {
    album.image.get_with_resolution(ImageResolution::Px350)
}

pub fn bc_track_to_song(
    track: &BcTrack,
    parent_album: Option<&BcAlbum>,
    date_added: i64,
) -> Song {
    let tralbum_type = match parent_album.map(|a| &a.item_type) {
        Some(AlbumType::Track) => 't',
        _ => 'a',
    };
    let tralbum_id = parent_album
        .map(|a| a.id)
        .or(track.album_id)
        .unwrap_or(track.id);
    let band_id = track.band_id;
    let id = format_track_id(band_id, tralbum_type, tralbum_id, track.id);

    let cover_high = track
        .image
        .get_with_resolution(ImageResolution::Px1200)
        .or_else(|| parent_album.and_then(bc_album_cover_high));
    let cover_low = track
        .image
        .get_with_resolution(ImageResolution::Px350)
        .or_else(|| parent_album.and_then(bc_album_cover_low));

    let playback_url = track
        .streaming_url
        .get("mp3-128")
        .or_else(|| track.streaming_url.values().next())
        .map(|url| PlaybackUrl {
            url: url.clone(),
            expires_at: None,
            decryption_key: None,
            cache_key: Some(format!("bandcamp:{}", track.id)),
        });

    let duration_secs = track.duration.unwrap_or(0.0).max(0.0) as f64;
    let album_name = track
        .album_title
        .clone()
        .or_else(|| parent_album.map(|a| a.title.clone()));
    let album_id = track
        .album_id
        .or_else(|| parent_album.filter(|a| a.item_type == AlbumType::Album).map(|a| a.id))
        .map(|aid| format_album_id(band_id, aid));

    let genres = parent_album
        .map(|a| {
            a.tags
                .iter()
                .map(|tag| Genre {
                    genre_id: Some(tag.normalized_name.clone()),
                    genre_name: Some(tag.name.clone()),
                    genre_song_count: 0.0,
                })
                .collect()
        })
        .unwrap_or_default();

    let year = parent_album.map(|a| a.release_date.format("%Y").to_string());
    let release_date = parent_album.map(|a| a.release_date.format("%Y-%m-%d").to_string());

    Song {
        song: Some(InnerSong {
            id: Some(id),
            title: Some(track.title.clone()),
            duration: Some(duration_to_proto(Duration::from_secs_f64(duration_secs))),
            song_cover_path_high: cover_high.clone(),
            song_cover_path_low: cover_low.clone(),
            playback_url,
            r#type: SongType::Url as i32,
            url: parent_album.map(|a| a.url.clone()),
            track_no: track.track_number.map(|n| n as f64),
            date_added: Some(date_added),
            year,
            date: release_date,
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }),
        album: album_name.map(|name| Album {
            album_id,
            album_name: Some(name),
            album_artist: Some(track.band_name.clone()),
            album_coverpath_high: cover_high,
            album_coverpath_low: cover_low,
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }),
        artists: vec![Artist {
            artist_id: Some(format_artist_id(band_id)),
            artist_name: Some(track.band_name.clone()),
            artist_coverpath: parent_album
                .and_then(|a| a.band.image.get_with_resolution(ImageResolution::Px1200)),
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }],
        genre: genres,
    }
}

pub fn bc_album_to_album(album: &BcAlbum) -> Album {
    Album {
        album_id: Some(format_album_id(album.band.id, album.id)),
        album_name: Some(album.title.clone()),
        album_artist: Some(album.album_artist.clone()),
        album_coverpath_high: bc_album_cover_high(album),
        album_coverpath_low: bc_album_cover_low(album),
        album_song_count: album.tracks.len() as f64,
        year: Some(album.release_date.format("%Y").to_string()),
        extension: Some(PACKAGE_NAME.to_string()),
    }
}

pub fn bc_artist_to_artist(artist: &BcArtist) -> Artist {
    Artist {
        artist_id: Some(format_artist_id(artist.id)),
        artist_name: Some(artist.name.clone()),
        artist_coverpath: artist.image.get_with_resolution(ImageResolution::Px1200),
        extension: Some(PACKAGE_NAME.to_string()),
        ..Default::default()
    }
}

pub fn bc_search_track_to_song(item: &SearchResultItemTrack, date_added: i64) -> Song {
    let tralbum_type = if item.album_id.is_some() { 'a' } else { 't' };
    let tralbum_id = item.album_id.unwrap_or(item.track_id);
    let cover_high = item.image.get_with_resolution(ImageResolution::Px1200);
    let cover_low = item.image.get_with_resolution(ImageResolution::Px350);

    Song {
        song: Some(InnerSong {
            id: Some(format_track_id(item.band_id, tralbum_type, tralbum_id, item.track_id)),
            title: Some(item.name.clone()),
            song_cover_path_high: cover_high.clone(),
            song_cover_path_low: cover_low.clone(),
            r#type: SongType::Url as i32,
            url: Some(item.url.item_url.clone()),
            date_added: Some(date_added),
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }),
        album: item.album_name.clone().map(|name| Album {
            album_id: item.album_id.map(|aid| format_album_id(item.band_id, aid)),
            album_name: Some(name),
            album_artist: Some(item.band_name.clone()),
            album_coverpath_high: cover_high,
            album_coverpath_low: cover_low,
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }),
        artists: vec![Artist {
            artist_id: Some(format_artist_id(item.band_id)),
            artist_name: Some(item.band_name.clone()),
            extension: Some(PACKAGE_NAME.to_string()),
            ..Default::default()
        }],
        genre: Vec::new(),
    }
}

pub fn bc_search_album_to_album(item: &SearchResultItemAlbum) -> Album {
    Album {
        album_id: Some(format_album_id(item.band_id, item.album_id)),
        album_name: Some(item.name.clone()),
        album_artist: Some(item.band_name.clone()),
        album_coverpath_high: item.image.get_with_resolution(ImageResolution::Px1200),
        album_coverpath_low: item.image.get_with_resolution(ImageResolution::Px350),
        extension: Some(PACKAGE_NAME.to_string()),
        ..Default::default()
    }
}

pub fn bc_search_artist_to_artist(item: &SearchResultItemArtist) -> Artist {
    Artist {
        artist_id: Some(format_artist_id(item.artist_id)),
        artist_name: Some(item.name.clone()),
        artist_coverpath: item.image.get_with_resolution(ImageResolution::Px1200),
        extension: Some(PACKAGE_NAME.to_string()),
        ..Default::default()
    }
}

pub fn map_search_results(
    items: Vec<SearchResultItem>,
    date_added: i64,
) -> (Vec<Song>, Vec<Album>, Vec<Artist>) {
    let mut songs = Vec::new();
    let mut albums = Vec::new();
    let mut artists = Vec::new();
    for item in items {
        match item {
            SearchResultItem::Track(t) => songs.push(bc_search_track_to_song(&t, date_added)),
            SearchResultItem::Album(a) => albums.push(bc_search_album_to_album(&a)),
            SearchResultItem::Artist(a) => artists.push(bc_search_artist_to_artist(&a)),
            SearchResultItem::Fan(_) => {}
        }
    }
    (songs, albums, artists)
}

pub fn virtual_playlists(collection_count: usize, wishlist_count: usize, following_count: usize) -> Vec<Playlist> {
    vec![
        Playlist {
            playlist_id: Some(VIRTUAL_COLLECTION_ID.to_string()),
            playlist_name: "Bandcamp Collection".to_string(),
            playlist_desc: Some("Albums and tracks purchased in your Bandcamp library".to_string()),
            playlist_song_count: collection_count as f64,
            extension: Some(PACKAGE_NAME.to_string()),
            library_item: Some(true),
            ..Default::default()
        },
        Playlist {
            playlist_id: Some(VIRTUAL_WISHLIST_ID.to_string()),
            playlist_name: "Bandcamp Wishlist".to_string(),
            playlist_desc: Some("Releases saved to your Bandcamp wishlist".to_string()),
            playlist_song_count: wishlist_count as f64,
            extension: Some(PACKAGE_NAME.to_string()),
            library_item: Some(true),
            ..Default::default()
        },
        Playlist {
            playlist_id: Some(VIRTUAL_FOLLOWING_ID.to_string()),
            playlist_name: "Bandcamp Following".to_string(),
            playlist_desc: Some("Latest releases from artists you follow on Bandcamp".to_string()),
            playlist_song_count: following_count as f64,
            extension: Some(PACKAGE_NAME.to_string()),
            library_item: Some(true),
            ..Default::default()
        },
    ]
}
