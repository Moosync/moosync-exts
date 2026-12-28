#![no_main]

use moosync_edk::{
    MoosyncResult,
    api::{
        self, Accounts, ContextMenu, DatabaseEvents, Extension, PlayerEvents, PlayerProvider,
        PreferenceEvents, Provider, duration_to_proto,
    },
    cache::{get_cache, set_cache, set_cache_with_ttl},
    error,
    handler::register_extension,
    info,
    types::{
        CapturedWebviewKey, CustomRequest, CustomRequestResponse, ExtensionAccountDetail,
        GetSecureRequest, OauthCallbackRequest, OauthCallbackResponse, PerformAccountLoginRequest,
        PerformAccountLoginResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, PreferenceChangedRequest, PreferenceData, PreferenceItem,
        PreferenceType, RegisterOauthRequest, RegisterUserPreferenceRequest,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedRecommendationsRequest, RequestedRecommendationsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse, RequestedSongFromIdRequest,
        RequestedSongFromIdResponse, SearchResult, SetAccountRequest, SetSecureRequest, Song,
        WebviewKeySelector, WebviewLoginConfig, WebviewStorageKind,
    },
};

mod cache_keys;
mod client;
mod matching;
mod pagination;
mod url_parser;
mod utils;

use client::AppleMusicClient;
use matching::{build_fallback_search_query, extract_own_catalog_id, select_best_fallback_match};
use url_parser::{AppleMusicQuery, classify_query};
use utils::{
    cast_prefdata, extract_media_user_token, google_struct_to_serde, serde_to_google_value,
    strip_id_prefix,
};

const MEDIA_USER_TOKEN_KEY: &str = "media_user_token";
const MEDIA_USER_TOKEN_COOKIE: &str = "media-user-token";
const APPLE_MUSIC_ORIGIN: &str = "https://music.apple.com";
const APPLE_MUSIC_LOGIN_URL: &str = "https://music.apple.com/login";
const APPLE_MUSIC_OAUTH_ROUTE: &str = "applemusic";

fn extract_captured_media_user_token(captured_keys: &[CapturedWebviewKey]) -> Option<String> {
    captured_keys
        .iter()
        .rev()
        .find(|entry| {
            entry.storage == WebviewStorageKind::WebviewStorageCookie as i32
                && entry.key == MEDIA_USER_TOKEN_COOKIE
                && !entry.value.trim().is_empty()
        })
        .map(|entry| entry.value.trim().to_string())
}

struct AppleMusic {
    client: AppleMusicClient,
}

impl AppleMusic {
    pub fn new() -> (Self, Option<String>) {
        let token = Self::get_stored_token();
        (
            Self {
                client: AppleMusicClient::new(token.clone()),
            },
            token,
        )
    }

    fn get_stored_token() -> Option<String> {
        let resp = api::get_secure(GetSecureRequest {
            data: Some(PreferenceData {
                key: MEDIA_USER_TOKEN_KEY.into(),
                ..Default::default()
            }),
        })
        .ok()?;
        let pref = resp.data?;
        cast_prefdata::<String>(pref)
            .ok()
            .flatten()
            .filter(|t| !t.trim().is_empty())
    }

    fn sync_account(&self, token: Option<&str>) {
        let logged_in = token.is_some_and(|t| !t.trim().is_empty());
        let username = if logged_in {
            self.client
                .get_username()
                .or_else(|| Some("Apple Music User".into()))
        } else {
            None
        };
        if let Err(e) = api::set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "apple_music".into(),
                package_name: "app.moosync.apple.music".into(),
                name: "Apple Music".into(),
                bg_color: "#FA233B".into(),
                logged_in,
                icon: String::new(),
                username,
            }),
        }) {
            error!("Failed to set Apple Music account state: {:?}", e);
        }
    }

    fn apply_user_token(&self, raw_input: &str) -> MoosyncResult<()> {
        let token = extract_media_user_token(raw_input)
            .ok_or("No valid media-user-token found in input")?;
        api::set_secure(SetSecureRequest {
            data: Some(PreferenceData {
                key: MEDIA_USER_TOKEN_KEY.into(),
                value: Some(serde_to_google_value(serde_json::Value::String(
                    token.clone(),
                ))),
                ..Default::default()
            }),
        })?;
        self.client.set_user_token(&token)?;
        self.sync_account(Some(&token));
        Ok(())
    }
}

impl Extension for AppleMusic {}
impl DatabaseEvents for AppleMusic {}
impl PlayerEvents for AppleMusic {}
impl ContextMenu for AppleMusic {}
impl PlayerProvider for AppleMusic {}

impl PreferenceEvents for AppleMusic {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref_args) = req.preference else {
            return Ok(());
        };
        if pref_args.key != MEDIA_USER_TOKEN_KEY {
            return Ok(());
        }
        let Some(st) = pref_args.value else {
            return Ok(());
        };
        let val = google_struct_to_serde(st);
        let token = val
            .get("value")
            .or_else(|| val.get(MEDIA_USER_TOKEN_KEY))
            .and_then(|v| v.as_str())
            .or_else(|| val.as_str());

        if let Some(token) = token {
            self.apply_user_token(token)?;
        }
        Ok(())
    }
}

impl Accounts for AppleMusic {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if args.login_status {
            return Ok(PerformAccountLoginResponse {
                url: APPLE_MUSIC_LOGIN_URL.into(),
                device_code: None,
                extra_content: None,
                webview: Some(WebviewLoginConfig {
                    completion_url_prefix: None,
                    keys: vec![WebviewKeySelector {
                        storage: WebviewStorageKind::WebviewStorageCookie as i32,
                        origin: APPLE_MUSIC_ORIGIN.into(),
                        key: MEDIA_USER_TOKEN_COOKIE.into(),
                        database: None,
                        store: None,
                    }],
                    auto_complete_on_keys: Some(true),
                    user_agent: None,
                }),
            });
        }

        if let Err(e) = api::set_secure(SetSecureRequest {
            data: Some(PreferenceData {
                key: MEDIA_USER_TOKEN_KEY.into(),
                value: None,
                ..Default::default()
            }),
        }) {
            error!("Failed to clear Apple Music token: {:?}", e);
        }
        self.client.set_user_token("")?;
        self.sync_account(None);
        Ok(PerformAccountLoginResponse {
            url: String::new(),
            device_code: None,
            extra_content: None,
            webview: None,
        })
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        let token = extract_captured_media_user_token(&req.captured_keys)
            .or_else(|| extract_media_user_token(&req.callback_uri))
            .ok_or("Apple Music login did not capture the media-user-token cookie")?;
        self.apply_user_token(&token)?;
        Ok(OauthCallbackResponse {
            extra_content: None,
        })
    }
}

impl Provider for AppleMusic {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let query_kind = classify_query(query);
        if matches!(
            query_kind,
            AppleMusicQuery::ForeignUrl | AppleMusicQuery::UnsupportedAppleUrl
        ) {
            return Ok(RequestedSearchResultResponse::default());
        }

        info!("Search requested for query: {}", query);
        let cache_key = cache_keys::search(query);
        if let Ok(Some(cached)) = get_cache::<SearchResult>(&cache_key) {
            return Ok(RequestedSearchResultResponse {
                songs: cached.songs,
                playlists: cached.playlists,
                artists: cached.artists,
                albums: cached.albums,
            });
        }

        let res = match query_kind {
            AppleMusicQuery::AppleMusic(target) => self.client.resolve_url(target)?,
            _ => self.client.search(query.to_string())?,
        };
        if !res.songs.is_empty()
            || !res.albums.is_empty()
            || !res.artists.is_empty()
            || !res.playlists.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &res, Some(7200));
        }
        Ok(RequestedSearchResultResponse {
            songs: res.songs,
            playlists: res.playlists,
            artists: res.artists,
            albums: res.albums,
        })
    }

    fn requested_song_from_id(
        &self,
        req: RequestedSongFromIdRequest,
    ) -> MoosyncResult<RequestedSongFromIdResponse> {
        let id = strip_id_prefix(&req.id, None);
        info!("Get song from ID: {}", id);
        let cache_key = cache_keys::song(id);
        if let Ok(Some(cached)) = get_cache::<Song>(&cache_key) {
            return Ok(RequestedSongFromIdResponse { song: Some(cached) });
        }

        let song = self.client.get_song(id)?;
        if let Some(ref s) = song {
            let _ = set_cache(&cache_key, s);
        }
        Ok(RequestedSongFromIdResponse { song })
    }

    fn requested_playlists(
        &self,
        req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        if !self.client.has_user_token() {
            return Err("Not logged in".into());
        }

        let cache_key = cache_keys::user_playlists();
        if !req.refresh {
            if let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key) {
                return Ok(cached);
            }
        }

        let playlists = self.client.get_playlists()?;
        let resp = RequestedPlaylistsResponse { playlists };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(3600));
        Ok(resp)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let id = strip_id_prefix(&req.id, Some("playlist:"));
        let page_token = req
            .page_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        info!("Get playlist songs: {}", id);
        let cache_key = cache_keys::playlist_songs(id, page_token);
        if !req.refresh {
            if let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key) {
                return Ok(cached);
            }
        }

        let (songs, next_page_token) = self.client.get_playlist_songs(id, page_token)?;
        let resp = RequestedPlaylistSongsResponse {
            songs,
            next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(3600));

        Ok(resp)
    }

    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.ok_or("No album provided")?;
        let id = album.album_id.unwrap_or_default();
        let clean_id = strip_id_prefix(&id, Some("album:"));
        let page_token = req
            .page_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        info!("Get album songs: {}", clean_id);
        let cache_key = cache_keys::album_songs(clean_id, page_token);
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let (songs, next_page_token) = self.client.get_album_songs(clean_id, page_token)?;
        let resp = RequestedAlbumSongsResponse {
            songs,
            next_page_token,
        };
        let _ = set_cache(&cache_key, &resp);

        Ok(resp)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.ok_or("No artist provided")?;
        let id = artist.artist_id.unwrap_or_default();
        let clean_id = strip_id_prefix(&id, Some("artist:"));
        let page_token = req
            .page_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        info!("Get artist songs: {}", clean_id);
        let cache_key = cache_keys::artist_songs(clean_id, page_token);
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let (songs, next_page_token) = self.client.get_artist_songs(clean_id, page_token)?;
        let resp = RequestedArtistSongsResponse {
            songs,
            next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(86400));

        Ok(resp)
    }

    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        info!("Get recommendations");
        let cache_key = cache_keys::recommendations();
        if !req.refresh {
            if let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key) {
                return Ok(cached);
            }
        }

        let songs = self.client.get_recommendations()?;
        let resp = RequestedRecommendationsResponse { songs };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(3600));

        Ok(resp)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        if !self.client.has_user_token() {
            return Err("Webplayback resolution failed: not logged in".into());
        }

        let song = req.song.ok_or("No song provided")?;
        let inner = song.song.ok_or("No inner song provided")?;
        let catalog_id = if let Some(own_id) = extract_own_catalog_id(
            inner.id.as_deref(),
            inner.extension.as_deref(),
            inner.url.as_deref(),
        ) {
            own_id
        } else {
            let artists: Vec<&str> = song
                .artists
                .iter()
                .filter_map(|artist| artist.artist_name.as_deref())
                .collect();
            let query = build_fallback_search_query(inner.title.as_deref(), &artists)
                .ok_or("Cannot resolve non-Apple Music song without title")?;
            let candidates = self.client.search_catalog_songs(&query, 10)?;
            select_best_fallback_match(
                inner.title.as_deref().unwrap_or_default(),
                &artists,
                song.album.as_ref().and_then(|album| album.album_name.as_deref()),
                inner.duration.as_ref().map(|duration| duration.seconds),
                &candidates,
            )
            .ok_or("No matching Apple Music track found")?
        };
        info!("Get playback details for: {}", catalog_id);

        let (url, drm_key, duration) = self.client.get_playback_details(&catalog_id)?;
        if drm_key.is_some() {
            info!("Acquired Widevine DRM decryption key for {}", catalog_id);
        }

        Ok(PlaybackDetailsRequestedResponse {
            url,
            duration: Some(duration_to_proto(duration.unwrap_or_default())),
            decryption_key: drm_key,
            ..Default::default()
        })
    }

    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        if req.request_id == "get_drm_key" {
            if let Some(ref payload) = req.payload {
                let val = google_struct_to_serde(payload.clone());
                if let Some(song_id) = val.get("song_id").and_then(|v| v.as_str()) {
                    let clean_id = strip_id_prefix(song_id, None);
                    let (_url, drm_key, _duration) = self.client.get_playback_details(clean_id)?;
                    return Ok(CustomRequestResponse {
                        mime_type: Some("text/plain".into()),
                        data: drm_key.map(|k| k.into_bytes()),
                        redirect_url: None,
                    });
                }
            }
        }

        Err("Unknown custom request".into())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing Apple Music extension");
    let (ext, token) = AppleMusic::new();
    ext.sync_account(token.as_deref());
    register_extension(Box::new(ext)).unwrap();

    if let Err(e) = api::register_oauth(RegisterOauthRequest {
        url: APPLE_MUSIC_OAUTH_ROUTE.into(),
    }) {
        error!("Failed to register Apple Music oauth route: {:?}", e);
    }

    if let Err(e) = api::register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![PreferenceItem {
            pref_type: PreferenceType::TextInputGroup as i32,
            title: "Media User Token".into(),
            id: MEDIA_USER_TOKEN_KEY.into(),
            subtitle: "Apple Music account media-user-token cookie".into(),
            ..Default::default()
        }],
    }) {
        error!("Failed to register Apple Music preferences: {:?}", e);
    }
    info!("Initialized Apple Music extension");
}

fn main() {}
