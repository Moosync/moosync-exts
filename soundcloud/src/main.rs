use std::time::Duration;

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{
        self, Accounts, ContextMenu, DatabaseEvents, Extension, PlayerEvents, PlayerProvider,
        PreferenceEvents, Provider, duration_to_proto,
    },
    cache::{INFINITE_CACHE_TTL, get_cache, set_cache_with_ttl},
    error,
    extensions_proto::{
        struct_proto::google::protobuf::{Struct as ProtoStruct, value::Kind},
        timestamp_proto::google::protobuf::Timestamp,
    },
    handler::register_extension,
    info,
    types::{
        ExtensionAccountDetail, GetNetworkStatusRequest, OauthCallbackRequest,
        OauthCallbackResponse,
        PerformAccountLoginRequest, PerformAccountLoginResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, Playlist, PreferenceChangedRequest, PreferenceData,
        PreferenceItem, PreferenceType, RegisterOauthRequest, RegisterUserPreferenceRequest,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse, SetAccountRequest,
        SystemTimeRequest, WebviewKeySelector, WebviewLoginConfig, WebviewStorageKind,
    },
    warn,
};

mod auth;
mod cache_keys;
mod client;
mod convert;
mod drm;
mod models;
mod url_parser;

use auth::{
    OAUTH_REFRESH_TOKEN_KEY, OAUTH_TOKEN_KEY, WIDEVINE_WVD_KEY, extract_token_from_text,
    extract_tokens_from_cookies,
};
use client::{SoundcloudClient, webview_user_agent};
use convert::{
    sc_playlist_to_album, sc_playlist_to_playlist, sc_track_to_song, sc_user_to_artist,
};
use drm::load_widevine_device;
use models::{
    LIKES_PLAYLIST_ID, PACKAGE_PREFIX, SOUNDCLOUD_LOGIN_URL, SOUNDCLOUD_ORIGIN, parse_sc_id,
    resolve_artist_name,
};
use url_parser::{SoundcloudQuery, classify_query};

const SEARCH_CACHE_TTL_SECS: u64 = 7200;
const LIST_CACHE_TTL_SECS: u64 = 3600;
const PLAYBACK_EXPIRY_SECS: i64 = 20 * 60;
const ACCOUNT_ID: &str = "soundcloud";
const ACCOUNT_PACKAGE_NAME: &str = "app.moosync.soundcloud";
const ACCOUNT_NAME: &str = "SoundCloud";
const ACCOUNT_BG_COLOR: &str = "#FF5500";
const DEFAULT_USERNAME: &str = "SoundCloud User";
const OAUTH_ROUTE: &str = "soundcloud";

struct SoundcloudExtension {
    client: SoundcloudClient,
}

impl SoundcloudExtension {
    fn new() -> Self {
        let oauth_token = Self::get_secure_string(OAUTH_TOKEN_KEY);
        let refresh_token = Self::get_secure_string(OAUTH_REFRESH_TOKEN_KEY);
        let widevine_wvd = Self::get_secure_string(WIDEVINE_WVD_KEY);
        Self {
            client: SoundcloudClient::new(oauth_token, refresh_token, widevine_wvd),
        }
    }

    fn is_online() -> bool {
        match api::get_network_status(GetNetworkStatusRequest {}) {
            Ok(resp) => resp.is_online,
            Err(err) => {
                error!("Failed to query network status: {:?}", err);
                true
            }
        }
    }

    fn save_playback_cache(track_id: i64, resp: &PlaybackDetailsRequestedResponse) {
        let cacheable = PlaybackDetailsRequestedResponse {
            url: resp.url.clone(),
            duration: resp.duration.clone(),
            cache_key: resp.cache_key.clone(),
            expires_at: resp.expires_at.clone(),
            decryption_key: None,
        };
        if let Err(err) = set_cache_with_ttl(
            &cache_keys::playback(track_id),
            &cacheable,
            Some(PLAYBACK_EXPIRY_SECS as u64),
        ) {
            error!(
                "Failed to save playback cache for track {}: {:?}",
                track_id, err
            );
        }

        let offline = PlaybackDetailsRequestedResponse {
            expires_at: None,
            ..cacheable
        };
        if let Err(err) = set_cache_with_ttl(
            &cache_keys::playback_offline(track_id),
            &offline,
            Some(INFINITE_CACHE_TTL),
        ) {
            error!(
                "Failed to save offline playback cache for track {}: {:?}",
                track_id, err
            );
        }

        if let Err(err) = Self::set_secure_string(
            &cache_keys::drm_key_secure(track_id),
            resp.decryption_key.as_deref(),
        ) {
            error!(
                "Failed to update DRM key in secure storage for track {}: {:?}",
                track_id, err
            );
        }
    }

    fn load_cached_playback(
        track_id: i64,
        key: &str,
    ) -> Option<PlaybackDetailsRequestedResponse> {
        let mut resp = get_cache::<PlaybackDetailsRequestedResponse>(key)
            .ok()
            .flatten()
            .filter(|r| !r.url.is_empty())?;
        resp.decryption_key = Self::get_secure_string(&cache_keys::drm_key_secure(track_id));
        Some(resp)
    }

    fn get_secure_string(key: &str) -> Option<String> {
        api::get_secure::<String>(key)
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn set_secure_string(key: &str, value: Option<&str>) -> MoosyncResult<()> {
        match value {
            Some(v) => api::set_secure(key, &v),
            None => api::delete_secure(key),
        }
    }

    fn current_unix_secs() -> Option<i64> {
        let resp = api::system_time(SystemTimeRequest {}).ok()?;
        Some(resp.timestamp as i64)
    }

    fn sync_account(&self, resolve_username: bool) {
        let logged_in = self.client.has_auth();
        let username = if logged_in {
            if resolve_username {
                match self.client.get_me() {
                    Ok(user) => {
                        resolve_artist_name(&user).or_else(|| Some(DEFAULT_USERNAME.to_string()))
                    }
                    Err(err) => {
                        warn!("Failed to fetch SoundCloud profile: {err:?}");
                        Some(DEFAULT_USERNAME.to_string())
                    }
                }
            } else {
                Some(DEFAULT_USERNAME.to_string())
            }
        } else {
            None
        };

        if let Err(err) = api::set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: ACCOUNT_ID.to_string(),
                package_name: ACCOUNT_PACKAGE_NAME.to_string(),
                name: ACCOUNT_NAME.to_string(),
                bg_color: ACCOUNT_BG_COLOR.to_string(),
                logged_in,
                icon: String::new(),
                username,
            }),
        }) {
            error!("Failed to set SoundCloud account state: {err:?}");
        }
    }

    fn apply_tokens(
        &self,
        oauth_token: String,
        refresh_token: Option<String>,
    ) -> MoosyncResult<()> {
        Self::set_secure_string(OAUTH_TOKEN_KEY, Some(&oauth_token))?;
        if let Some(ref refresh) = refresh_token {
            Self::set_secure_string(OAUTH_REFRESH_TOKEN_KEY, Some(refresh))?;
        }
        self.client.set_tokens(Some(oauth_token), refresh_token);
        self.sync_account(true);
        Ok(())
    }

    fn extract_pref_string(st: ProtoStruct, key: &str) -> Option<String> {
        let val = st.fields.get("value").or_else(|| st.fields.get(key))?;
        match &val.kind {
            Some(Kind::StringValue(s)) => Some(s.clone()),
            _ => None,
        }
    }
}

impl Extension for SoundcloudExtension {}
impl DatabaseEvents for SoundcloudExtension {}
impl PlayerEvents for SoundcloudExtension {}
impl PlayerProvider for SoundcloudExtension {}
impl ContextMenu for SoundcloudExtension {}

impl PreferenceEvents for SoundcloudExtension {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref_args) = req.preference else {
            return Ok(());
        };
        let Some(st) = pref_args.value else {
            return Ok(());
        };

        if pref_args.key == OAUTH_TOKEN_KEY {
            if let Some(raw) = Self::extract_pref_string(st, OAUTH_TOKEN_KEY) {
                let token = extract_token_from_text(&raw, &[OAUTH_TOKEN_KEY]).ok_or_else(|| {
                    MoosyncError::String("No valid oauth_token found in input".to_string())
                })?;
                let (_, existing_refresh) = self.client.current_tokens();
                self.apply_tokens(token, existing_refresh)?;
            }
            return Ok(());
        }

        if pref_args.key == WIDEVINE_WVD_KEY {
            if let Some(raw) = Self::extract_pref_string(st, WIDEVINE_WVD_KEY) {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    Self::set_secure_string(WIDEVINE_WVD_KEY, None)?;
                    self.client.set_widevine_wvd(None);
                } else {
                    load_widevine_device(Some(trimmed)).map_err(MoosyncError::String)?;
                    Self::set_secure_string(WIDEVINE_WVD_KEY, Some(trimmed))?;
                    self.client.set_widevine_wvd(Some(trimmed.to_string()));
                }
            }
            return Ok(());
        }

        Ok(())
    }
}

impl Accounts for SoundcloudExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if args.login_status {
            return Ok(PerformAccountLoginResponse {
                url: SOUNDCLOUD_LOGIN_URL.to_string(),
                device_code: None,
                extra_content: None,
                webview: Some(WebviewLoginConfig {
                    completion_url_prefix: None,
                    keys: vec![
                        WebviewKeySelector {
                            storage: WebviewStorageKind::WebviewStorageCookie as i32,
                            origin: SOUNDCLOUD_ORIGIN.to_string(),
                            key: OAUTH_TOKEN_KEY.to_string(),
                            database: None,
                            store: None,
                        },
                        WebviewKeySelector {
                            storage: WebviewStorageKind::WebviewStorageCookie as i32,
                            origin: SOUNDCLOUD_ORIGIN.to_string(),
                            key: OAUTH_REFRESH_TOKEN_KEY.to_string(),
                            database: None,
                            store: None,
                        },
                    ],
                    auto_complete_on_keys: Some(true),
                    user_agent: Some(webview_user_agent().to_string()),
                }),
            });
        }

        if let Err(err) = Self::set_secure_string(OAUTH_TOKEN_KEY, None) {
            error!("Failed to clear SoundCloud oauth_token: {err:?}");
        }
        if let Err(err) = Self::set_secure_string(OAUTH_REFRESH_TOKEN_KEY, None) {
            error!("Failed to clear SoundCloud oauth_refresh_token: {err:?}");
        }
        self.client.set_tokens(None, None);
        self.sync_account(false);
        Ok(PerformAccountLoginResponse {
            url: String::new(),
            device_code: None,
            extra_content: None,
            webview: None,
        })
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        let cookie_entries: Vec<(String, String)> = req
            .captured_keys
            .iter()
            .filter(|entry| entry.storage == WebviewStorageKind::WebviewStorageCookie as i32)
            .map(|entry| (entry.key.clone(), entry.value.clone()))
            .collect();

        let tokens =
            extract_tokens_from_cookies(&cookie_entries, &req.callback_uri).ok_or_else(|| {
                MoosyncError::String(
                    "SoundCloud login did not capture the oauth_token cookie".to_string(),
                )
            })?;

        self.apply_tokens(tokens.oauth_token, tokens.refresh_token)?;
        Ok(OauthCallbackResponse {
            extra_content: None,
        })
    }
}

impl Provider for SoundcloudExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let query_kind = classify_query(query);
        if matches!(query_kind, SoundcloudQuery::ForeignUrl) {
            return Ok(RequestedSearchResultResponse::default());
        }

        let cache_key = cache_keys::search(query, self.client.has_auth());
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let results = match query_kind {
            SoundcloudQuery::Url(url) => self.client.resolve_url(&url)?,
            SoundcloudQuery::SearchTerm => self.client.search(query)?,
            SoundcloudQuery::ForeignUrl => return Ok(RequestedSearchResultResponse::default()),
        };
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

        if !Self::is_online() {
            return Self::load_cached_playback(track_id, &cache_keys::playback_offline(track_id))
                .ok_or_else(|| {
                    MoosyncError::String(
                        "Offline and no cached SoundCloud playback details found".to_string(),
                    )
                });
        }

        if let Some(cached) =
            Self::load_cached_playback(track_id, &cache_keys::playback(track_id))
        {
            return Ok(cached);
        }

        let resolved = match self.client.resolve_playback(track_id) {
            Ok(resolved) => resolved,
            Err(err) => {
                if let Some(offline) =
                    Self::load_cached_playback(track_id, &cache_keys::playback_offline(track_id))
                {
                    return Ok(offline);
                }
                return Err(err);
            }
        };

        let expires_at = Self::current_unix_secs().map(|now| Timestamp {
            seconds: now + PLAYBACK_EXPIRY_SECS,
            nanos: 0,
        });

        let resp = PlaybackDetailsRequestedResponse {
            duration: Some(duration_to_proto(Duration::from_millis(
                resolved.duration_ms,
            ))),
            url: resolved.url,
            decryption_key: resolved.decryption_key,
            expires_at,
            cache_key: Some(format!("soundcloud:{track_id}")),
        };
        Self::save_playback_cache(track_id, &resp);
        Ok(resp)
    }

    fn requested_playlists(
        &self,
        req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        if !self.client.has_auth() {
            return Err(MoosyncError::String("Not logged in".to_string()));
        }

        let cache_key = cache_keys::user_playlists();
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key)
        {
            return Ok(cached);
        }

        let user_playlists = self.client.get_user_playlists()?;
        let mut playlists = Vec::with_capacity(user_playlists.len() + 1);
        playlists.push(Playlist {
            playlist_id: Some(LIKES_PLAYLIST_ID.to_string()),
            playlist_name: "SoundCloud Likes".to_string(),
            playlist_desc: Some("Tracks you liked on SoundCloud".to_string()),
            ..Default::default()
        });
        for playlist in &user_playlists {
            playlists.push(sc_playlist_to_playlist(playlist));
        }

        let response = RequestedPlaylistsResponse { playlists };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(LIST_CACHE_TTL_SECS));
        Ok(response)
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

        let raw_id = req.id.trim_start_matches(PACKAGE_PREFIX);
        if raw_id == LIKES_PLAYLIST_ID {
            let cache_key = cache_keys::liked_tracks(req.page_token.as_deref());
            if !req.refresh
                && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
            {
                return Ok(cached);
            }
            let (tracks, next_page_token) =
                self.client.get_liked_tracks(req.page_token.as_deref())?;
            let date_added = Self::current_unix_secs().unwrap_or(0);
            let songs = tracks
                .iter()
                .map(|t| sc_track_to_song(t, true, date_added))
                .collect();
            let response = RequestedPlaylistSongsResponse {
                songs,
                next_page_token,
            };
            let _ = set_cache_with_ttl(&cache_key, &response, Some(LIST_CACHE_TTL_SECS));
            return Ok(response);
        }

        let cache_key = cache_keys::playlist_songs(&req.id);
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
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
    extension.sync_account(false);
    register_extension(Box::new(extension)).unwrap();

    if let Err(err) = api::register_oauth(RegisterOauthRequest {
        url: OAUTH_ROUTE.to_string(),
    }) {
        error!("Failed to register SoundCloud oauth route: {err:?}");
    }

    if let Err(err) = api::register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "OAuth Token".to_string(),
                id: OAUTH_TOKEN_KEY.to_string(),
                subtitle: "SoundCloud oauth_token cookie for Go+ and library access".to_string(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Widevine Device (WVD base64)".to_string(),
                id: WIDEVINE_WVD_KEY.to_string(),
                subtitle: "Optional base64-encoded Widevine L3 .wvd override (leave empty for bundled device)".to_string(),
                ..Default::default()
            },
        ],
    }) {
        error!("Failed to register SoundCloud preferences: {err:?}");
    }

    info!("Initialized SoundCloud extension");
}

fn main() {}
