use std::path::Path;
use std::time::Duration;

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{
        self, Accounts, PreferenceEvents, Provider, duration_to_proto, extract_pref_value,
        is_online, is_pref_key, text_input_pref, unix_timestamp,
    },
    cache::{get_cache, set_cache_with_ttl},
    error,
    handler::register_extension,
    info,
    types::{
        ExtensionAccountDetail, OauthCallbackRequest, OauthCallbackResponse,
        PerformAccountLoginRequest, PerformAccountLoginResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, Playlist, PreferenceChangedRequest, PreferenceItem,
        PreferenceType, RegisterOauthRequest, RegisterUserPreferenceRequest,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse, SetAccountRequest, Song,
        Timestamp, WebviewKeySelector, WebviewLoginConfig, WebviewStorageKind,
    },
    warn,
};

mod auth;
mod cache_keys;
mod client;
mod convert;
mod drm;
mod matching;
mod models;
mod url_parser;

use auth::{
    OAUTH_REFRESH_TOKEN_KEY, OAUTH_TOKEN_KEY, extract_token_from_text,
    extract_tokens_from_cookies,
};
use client::{ResolvedPlayback, SoundcloudClient, webview_user_agent};
use convert::{
    sc_playlist_to_album, sc_playlist_to_playlist, sc_track_to_song, sc_user_to_artist,
};
use drm::{WVD_GUEST_PATH, WVD_PREF_KEY, load_widevine_device_from_path};
use matching::{
    TrackMatchCandidate, build_fallback_search_query, extract_own_track_id, rank_fallback_matches,
};
use models::{
    LIKES_PLAYLIST_ID, PACKAGE_PREFIX, SOUNDCLOUD_LOGIN_URL, SOUNDCLOUD_ORIGIN,
    effective_duration_ms, parse_sc_id, resolve_artist_name,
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
        Self {
            client: SoundcloudClient::new(oauth_token, refresh_token),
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
            None,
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

    fn build_playback_response(
        track_id: i64,
        resolved: ResolvedPlayback,
    ) -> PlaybackDetailsRequestedResponse {
        let expires_at = Self::current_unix_secs().map(|now| Timestamp {
            seconds: now + PLAYBACK_EXPIRY_SECS,
            nanos: 0,
        });
        PlaybackDetailsRequestedResponse {
            duration: Some(duration_to_proto(Duration::from_millis(
                resolved.duration_ms,
            ))),
            url: resolved.url,
            decryption_key: resolved.decryption_key,
            expires_at,
            cache_key: Some(format!("soundcloud:{track_id}")),
        }
    }

    fn resolve_own_playback(
        &self,
        track_id: i64,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        if !is_online() {
            return Self::load_cached_playback(track_id, &cache_keys::playback_offline(track_id))
                .ok_or_else(|| {
                    MoosyncError::String(
                        "Offline and no cached SoundCloud playback details found".to_string(),
                    )
                });
        }

        if let Some(cached) = Self::load_cached_playback(track_id, &cache_keys::playback(track_id))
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

        let resp = Self::build_playback_response(track_id, resolved);
        Self::save_playback_cache(track_id, &resp);
        Ok(resp)
    }

    fn resolve_fallback_playback(
        &self,
        song: &Song,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let inner = song
            .song
            .as_ref()
            .ok_or_else(|| MoosyncError::String("Missing song details".to_string()))?;
        let artists: Vec<&str> = song
            .artists
            .iter()
            .filter_map(|artist| artist.artist_name.as_deref())
            .collect();
        let query = build_fallback_search_query(inner.title.as_deref(), &artists).ok_or_else(
            || MoosyncError::String("Cannot resolve non-SoundCloud song without title".to_string()),
        )?;

        let fallback_key = cache_keys::fallback_track(&query);
        let cached_track_id = get_cache::<i64>(&fallback_key).ok().flatten();

        if !is_online() {
            if let Some(track_id) = cached_track_id
                && let Some(cached) =
                    Self::load_cached_playback(track_id, &cache_keys::playback_offline(track_id))
            {
                return Ok(cached);
            }
            return Err(MoosyncError::String(
                "Offline and no cached SoundCloud playback details found".to_string(),
            ));
        }

        if let Some(track_id) = cached_track_id {
            if let Some(cached) =
                Self::load_cached_playback(track_id, &cache_keys::playback(track_id))
            {
                return Ok(cached);
            }
            if let Ok(resolved) = self.client.resolve_playback(track_id) {
                let resp = Self::build_playback_response(track_id, resolved);
                Self::save_playback_cache(track_id, &resp);
                return Ok(resp);
            }
        }

        let tracks = match self.client.search_tracks(&query, 15) {
            Ok(tracks) => tracks,
            Err(err) => {
                if let Some(track_id) = cached_track_id
                    && let Some(offline) = Self::load_cached_playback(
                        track_id,
                        &cache_keys::playback_offline(track_id),
                    )
                {
                    return Ok(offline);
                }
                return Err(err);
            }
        };

        let candidates: Vec<TrackMatchCandidate> = tracks
            .iter()
            .map(|track| TrackMatchCandidate {
                id: track.id,
                title: track.title.clone(),
                artist: track
                    .user
                    .as_ref()
                    .and_then(resolve_artist_name)
                    .unwrap_or_default(),
                duration_ms: Some(effective_duration_ms(track, false)),
            })
            .collect();

        let matched_ids = rank_fallback_matches(
            inner.title.as_deref().unwrap_or_default(),
            &artists,
            inner.duration.as_ref().map(|d| d.seconds),
            &candidates,
        );
        if matched_ids.is_empty() {
            return Err(MoosyncError::String(
                "No matching SoundCloud track found".to_string(),
            ));
        }

        let mut last_err = None;
        for track_id in matched_ids {
            let Some(track) = tracks.iter().find(|t| t.id == track_id) else {
                continue;
            };
            match self.client.resolve_track_playback(track) {
                Ok(resolved) => {
                    let resp = Self::build_playback_response(track.id, resolved);
                    if let Err(err) = set_cache_with_ttl(&fallback_key, &track.id, None) {
                        error!(
                            "Failed to save fallback track cache for '{query}': {:?}",
                            err
                        );
                    }
                    Self::save_playback_cache(track.id, &resp);
                    return Ok(resp);
                }
                Err(err) => {
                    warn!(
                        "Matched SoundCloud fallback track {} failed playback resolution: {:?}",
                        track.id, err
                    );
                    last_err = Some(err);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| {
            MoosyncError::String("No matching SoundCloud track found".to_string())
        }))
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
        unix_timestamp().ok().map(|ts| ts as i64)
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
}

moosync_edk::impl_default_traits!(
    SoundcloudExtension: DatabaseEvents, PlayerEvents, PlayerProvider, ContextMenu
);

impl PreferenceEvents for SoundcloudExtension {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref_args) = req.preference else {
            return Ok(());
        };

        if is_pref_key(&pref_args.key, WVD_PREF_KEY) {
            match load_widevine_device_from_path(Path::new(WVD_GUEST_PATH)) {
                Ok(Some(_)) => info!("Validated configured SoundCloud Widevine (.wvd) device"),
                Ok(None) => info!("SoundCloud Widevine (.wvd) device cleared"),
                Err(err) => {
                    error!("Invalid SoundCloud Widevine (.wvd) device file: {err}");
                    return Err(MoosyncError::String(err));
                }
            }
            return Ok(());
        }

        let Some(st) = pref_args.value else {
            return Ok(());
        };

        if is_pref_key(&pref_args.key, OAUTH_TOKEN_KEY) {
            if let Ok(Some(raw)) = extract_pref_value::<String>(st, OAUTH_TOKEN_KEY) {
                let token = extract_token_from_text(&raw, &[OAUTH_TOKEN_KEY]).ok_or_else(|| {
                    MoosyncError::String("No valid oauth_token found in input".to_string())
                })?;
                let (_, existing_refresh) = self.client.current_tokens();
                self.apply_tokens(token, existing_refresh)?;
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
        let song = req
            .song
            .ok_or_else(|| MoosyncError::String("Missing song".to_string()))?;
        let inner = song
            .song
            .as_ref()
            .ok_or_else(|| MoosyncError::String("Missing song details".to_string()))?;

        if let Some(track_id) =
            extract_own_track_id(inner.id.as_deref(), inner.extension.as_deref())
        {
            return self.resolve_own_playback(track_id);
        }

        let is_malformed_own = inner
            .id
            .as_deref()
            .is_some_and(|id| id.starts_with(PACKAGE_PREFIX))
            || inner.extension.as_deref() == Some(ACCOUNT_PACKAGE_NAME);
        let has_title = inner
            .title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty());
        if is_malformed_own && !has_title {
            let raw_id = inner.id.as_deref().unwrap_or_default();
            return Err(MoosyncError::String(
                parse_sc_id(raw_id)
                    .err()
                    .unwrap_or_else(|| format!("Invalid SoundCloud ID '{raw_id}'")),
            ));
        }

        self.resolve_fallback_playback(&song)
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
            text_input_pref(
                OAUTH_TOKEN_KEY,
                "OAuth Token",
                "SoundCloud oauth_token cookie for Go+ and library access",
                None,
            ),
            PreferenceItem {
                pref_type: PreferenceType::SingleFileInput as i32,
                id: WVD_PREF_KEY.to_string(),
                title: "Widevine Device (.wvd)".to_string(),
                subtitle: "Optional Widevine L3 .wvd file to unlock Go+ and encrypted 256 kbps HQ streams".to_string(),
                validation: "wvd".to_string(),
                ..Default::default()
            },
        ],
    }) {
        error!("Failed to register SoundCloud preferences: {err:?}");
    }

    info!("Initialized SoundCloud extension");
}

fn main() {}
