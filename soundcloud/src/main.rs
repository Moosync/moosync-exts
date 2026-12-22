use std::time::Duration;

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{
        self, Accounts, ContextMenu, DatabaseEvents, Extension, PlayerEvents, PlayerProvider,
        PreferenceEvents, Provider, duration_to_proto,
    },
    cache::{get_cache, set_cache_with_ttl},
    extensions_proto::timestamp_proto::google::protobuf::Timestamp,
    handler::register_extension,
    info,
    types::{
        PlaybackDetailsRequestedRequest, PlaybackDetailsRequestedResponse,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedSearchResultRequest,
        RequestedSearchResultResponse, SystemTimeRequest,
    },
};

mod cache_keys;
mod client;
mod convert;
mod models;

use client::SoundcloudClient;
use convert::{
    sc_playlist_to_album, sc_playlist_to_playlist, sc_track_to_song, sc_user_to_artist,
};
use models::{PACKAGE_PREFIX, parse_sc_id};

const SEARCH_CACHE_TTL_SECS: u64 = 7200;
const LIST_CACHE_TTL_SECS: u64 = 3600;
const PLAYBACK_EXPIRY_SECS: i64 = 20 * 60;

struct SoundcloudExtension {
    client: SoundcloudClient,
}

impl SoundcloudExtension {
    fn new() -> Self {
        Self {
            client: SoundcloudClient::new(),
        }
    }

    fn current_unix_secs() -> Option<i64> {
        let resp = api::system_time(SystemTimeRequest {}).ok()?;
        Some(resp.timestamp as i64)
    }
}

impl Extension for SoundcloudExtension {}
impl DatabaseEvents for SoundcloudExtension {}
impl PlayerEvents for SoundcloudExtension {}
impl PlayerProvider for SoundcloudExtension {}
impl ContextMenu for SoundcloudExtension {}
impl PreferenceEvents for SoundcloudExtension {}
impl Accounts for SoundcloudExtension {}

impl Provider for SoundcloudExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let cache_key = cache_keys::search(&req.query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let results = self.client.search(&req.query)?;
        let date_added = Self::current_unix_secs().unwrap_or(0);

        let songs = results
            .tracks
            .iter()
            .map(|t| sc_track_to_song(t, false, date_added))
            .collect();
        let artists = results
            .artists
            .iter()
            .filter_map(sc_user_to_artist)
            .collect();
        let albums = results.albums.iter().map(sc_playlist_to_album).collect();
        let playlists = results
            .playlists
            .iter()
            .map(sc_playlist_to_playlist)
            .collect();

        let response = RequestedSearchResultResponse {
            songs,
            playlists,
            artists,
            albums,
        };
        if !response.songs.is_empty()
            || !response.playlists.is_empty()
            || !response.artists.is_empty()
            || !response.albums.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &response, Some(SEARCH_CACHE_TTL_SECS));
        }
        Ok(response)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let raw_id = req
            .song
            .and_then(|s| s.song)
            .and_then(|inner| inner.id)
            .ok_or_else(|| MoosyncError::String("Missing song id".to_string()))?;
        let track_id = parse_sc_id(&raw_id).map_err(MoosyncError::String)?;
        let (url, duration_ms) = self.client.resolve_playback(track_id)?;

        let expires_at = Self::current_unix_secs().map(|now| Timestamp {
            seconds: now + PLAYBACK_EXPIRY_SECS,
            nanos: 0,
        });

        Ok(PlaybackDetailsRequestedResponse {
            duration: Some(duration_to_proto(Duration::from_millis(duration_ms))),
            url,
            decryption_key: None,
            expires_at,
            cache_key: Some(format!("soundcloud:{track_id}")),
        })
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        if !req.id.starts_with(PACKAGE_PREFIX) {
            return Err(MoosyncError::String(
                "Not a playlist reported by this extension".to_string(),
            ));
        }
        let cache_key = cache_keys::playlist_songs(&req.id);
        if let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let playlist_id = parse_sc_id(&req.id).map_err(MoosyncError::String)?;
        let tracks = self.client.get_playlist_tracks(playlist_id)?;
        let date_added = Self::current_unix_secs().unwrap_or(0);
        let songs = tracks
            .iter()
            .map(|t| sc_track_to_song(t, true, date_added))
            .collect();
        let response = RequestedPlaylistSongsResponse {
            songs,
            next_page_token: None,
        };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(LIST_CACHE_TTL_SECS));
        Ok(response)
    }

    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let raw_id = req
            .album
            .and_then(|a| a.album_id)
            .ok_or_else(|| MoosyncError::String("Missing album id".to_string()))?;
        let cache_key = cache_keys::album_songs(&raw_id);
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let album_id = parse_sc_id(&raw_id).map_err(MoosyncError::String)?;
        let tracks = self.client.get_playlist_tracks(album_id)?;
        let date_added = Self::current_unix_secs().unwrap_or(0);
        let songs = tracks
            .iter()
            .map(|t| sc_track_to_song(t, true, date_added))
            .collect();
        let response = RequestedAlbumSongsResponse {
            songs,
            next_page_token: None,
        };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(LIST_CACHE_TTL_SECS));
        Ok(response)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let raw_id = req
            .artist
            .and_then(|a| a.artist_id)
            .ok_or_else(|| MoosyncError::String("Missing artist id".to_string()))?;
        let cache_key = cache_keys::artist_songs(&raw_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let artist_id = parse_sc_id(&raw_id).map_err(MoosyncError::String)?;
        let (tracks, next_page_token) = self
            .client
            .get_artist_tracks(artist_id, req.page_token.as_deref())?;
        let date_added = Self::current_unix_secs().unwrap_or(0);
        let songs = tracks
            .iter()
            .map(|t| sc_track_to_song(t, true, date_added))
            .collect();
        let response = RequestedArtistSongsResponse {
            songs,
            next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(LIST_CACHE_TTL_SECS));
        Ok(response)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing SoundCloud extension");
    let extension = SoundcloudExtension::new();
    register_extension(Box::new(extension)).unwrap();
    info!("Initialized SoundCloud extension");
}

fn main() {}
