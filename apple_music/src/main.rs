#![no_main]

use std::collections::HashSet;

use moosync_edk::{
    MoosyncResult,
    api::{
        self, Accounts, PreferenceEvents, Provider, duration_to_proto, extract_pref_value,
        is_online, is_pref_key, text_input_pref,
    },
    cache::{get_cache, set_cache, set_cache_with_ttl},
    error,
    handler::register_extension,
    info,
    types::{
        CapturedWebviewKey, CustomRequest, CustomRequestResponse, ExtensionAccountDetail,
        OauthCallbackRequest, OauthCallbackResponse, PerformAccountLoginRequest,
        PerformAccountLoginResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, PreferenceChangedRequest, RecommendationContext,
        RegisterOauthRequest, RegisterUserPreferenceRequest, RequestedAlbumSongsRequest,
        RequestedAlbumSongsResponse, RequestedArtistSongsRequest, RequestedArtistSongsResponse,
        RequestedPlaylistSongsRequest, RequestedPlaylistSongsResponse, RequestedPlaylistsRequest,
        RequestedPlaylistsResponse, RequestedRecommendationsRequest,
        RequestedRecommendationsResponse, RequestedSearchResultRequest,
        RequestedSearchResultResponse, RequestedSongFromIdRequest, RequestedSongFromIdResponse,
        SearchResult, SetAccountRequest, Song, WebviewKeySelector, WebviewLoginConfig,
        WebviewStorageKind,
    },
    warn,
};

mod cache_keys;
mod client;
mod matching;
mod pagination;
mod pssh;
mod recommendations;
mod url_parser;
mod utils;

use cache_keys::{RECOMMENDATIONS_EXPLORE_TTL_SECS, RECOMMENDATIONS_HISTORY_TTL_SECS};
use client::AppleMusicClient;
use matching::{build_fallback_search_query, extract_own_catalog_id, select_best_fallback_match};
use recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds,
    extract_owned_catalog_artist_id, history_fingerprint, interleave_groups, interleave_lists,
    resolve_recommendation_limit, sample_diverse_seeds,
};
use url_parser::{AppleMusicQuery, classify_query};
use utils::{extract_media_user_token, strip_id_prefix};

const MAX_RECOMMENDATION_SEEDS: usize = 4;
const SIMILAR_ARTISTS_PER_SEED: usize = 3;
const MAX_SIMILAR_ARTISTS_TOTAL: usize = 6;
const TOP_SONGS_PER_ARTIST: usize = 8;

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

    fn get_secure_string(key: &str) -> Option<String> {
        api::get_secure::<String>(key)
            .ok()
            .flatten()
            .filter(|v| !v.trim().is_empty())
    }

    fn save_offline_playback(
        catalog_id: &str,
        resp: &PlaybackDetailsRequestedResponse,
        fallback_query: Option<&str>,
    ) {
        let offline = PlaybackDetailsRequestedResponse {
            url: resp.url.clone(),
            duration: resp.duration.clone(),
            cache_key: resp.cache_key.clone(),
            decryption_key: None,
            expires_at: None,
            widevine: None,
        };
        if let Err(err) = set_cache_with_ttl(
            &cache_keys::playback_offline(catalog_id),
            &offline,
            None,
        ) {
            error!(
                "Failed to save offline playback cache for {}: {:?}",
                catalog_id, err
            );
        }
        if let Some(query) = fallback_query
            && let Err(err) = set_cache_with_ttl(
                &cache_keys::fallback_match(query),
                &offline,
                None,
            )
        {
            error!(
                "Failed to save fallback offline playback cache for {}: {:?}",
                query, err
            );
        }
    }

    fn load_offline_playback(
        catalog_id: Option<&str>,
        fallback_query: Option<&str>,
    ) -> Option<PlaybackDetailsRequestedResponse> {
        let mut cached = if let Some(id) = catalog_id {
            get_cache::<PlaybackDetailsRequestedResponse>(&cache_keys::playback_offline(id))
                .ok()
                .flatten()
        } else {
            None
        };
        if cached.is_none()
            && let Some(query) = fallback_query
        {
            cached = get_cache::<PlaybackDetailsRequestedResponse>(&cache_keys::fallback_match(
                query,
            ))
            .ok()
            .flatten();
        }
        cached.filter(|r| !r.url.is_empty())
    }

    fn get_stored_token() -> Option<String> {
        Self::get_secure_string(MEDIA_USER_TOKEN_KEY)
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
        api::set_secure(MEDIA_USER_TOKEN_KEY, &token)?;
        self.client.set_user_token(&token)?;
        self.sync_account(Some(&token));
        Ok(())
    }

    /// Resolves a seed song to an Apple Music catalog artist ID via strict ID validation or search.
    fn resolve_seed_artist_id(&self, seed: &Song) -> Option<String> {
        if let Some(artist) = seed.artists.first()
            && let Some(artist_id) = extract_owned_catalog_artist_id(
                artist.artist_id.as_deref(),
                artist.extension.as_deref(),
            )
        {
            return Some(artist_id);
        }

        let inner = seed.song.as_ref();
        if let Some(catalog_song_id) = extract_own_catalog_id(
            inner.and_then(|s| s.id.as_deref()),
            inner.and_then(|s| s.extension.as_deref()),
            inner.and_then(|s| s.url.as_deref()),
        ) {
            match self.client.get_song_artist_ids(&catalog_song_id) {
                Ok(artist_ids) => {
                    if let Some(first_artist) = artist_ids.into_iter().next() {
                        return Some(first_artist);
                    }
                }
                Err(err) => {
                    warn!("Apple Music song artist lookup failed for {catalog_song_id}: {err:?}");
                }
            }
        }

        let artists: Vec<&str> = seed
            .artists
            .iter()
            .filter_map(|a| a.artist_name.as_deref())
            .map(str::trim)
            .filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case("unknown artist"))
            .collect();
        if let Some(primary_artist) = artists.first() {
            match self
                .client
                .search_catalog_artist_id(primary_artist, Some(primary_artist))
            {
                Ok(Some(artist_id)) => return Some(artist_id),
                Ok(None) => {}
                Err(err) => {
                    warn!("Apple Music artist search failed for '{primary_artist}': {err:?}");
                }
            }
        }

        let query = build_fallback_search_query(inner.and_then(|s| s.title.as_deref()), &artists)?;
        let candidates = match self.client.search_catalog_songs(&query, 5) {
            Ok(candidates) => candidates,
            Err(err) => {
                warn!("Apple Music seed song search failed for '{query}': {err:?}");
                return None;
            }
        };
        let matched_song_id = select_best_fallback_match(
            inner.and_then(|s| s.title.as_deref()).unwrap_or_default(),
            &artists,
            seed.album.as_ref().and_then(|a| a.album_name.as_deref()),
            inner.and_then(|s| s.duration.as_ref()).map(|d| d.seconds),
            &candidates,
        )?;
        match self.client.get_song_artist_ids(&matched_song_id) {
            Ok(ids) => ids.into_iter().next(),
            Err(err) => {
                warn!("Apple Music matched song artist lookup failed for {matched_song_id}: {err:?}");
                None
            }
        }
    }

    /// Expands seed catalog artist IDs into up to `MAX_SIMILAR_ARTISTS_TOTAL` similar artists.
    fn expand_similar_artist_ids(&self, seed_artist_ids: &[String]) -> Vec<String> {
        let mut target_artist_ids = Vec::new();
        let mut seen_targets = HashSet::new();
        for seed_artist_id in seed_artist_ids {
            let similar = match self
                .client
                .get_similar_artist_ids(seed_artist_id, SIMILAR_ARTISTS_PER_SEED)
            {
                Ok(ids) => ids,
                Err(err) => {
                    warn!("Apple Music similar-artists failed for {seed_artist_id}: {err:?}");
                    Vec::new()
                }
            };
            let candidates = if similar.is_empty() {
                vec![seed_artist_id.clone()]
            } else {
                similar
            };
            for candidate_id in candidates {
                if target_artist_ids.len() >= MAX_SIMILAR_ARTISTS_TOTAL {
                    break;
                }
                if seen_targets.insert(candidate_id.clone()) {
                    target_artist_ids.push(candidate_id);
                }
            }
        }
        target_artist_ids
    }

    /// Generates history-seeded catalog recommendations via similar artists and top songs.
    fn collect_history_seeded_songs(&self, seed_source: &[Song]) -> Vec<Song> {
        let mut seed_artist_ids = Vec::new();
        let mut seen_seed_artists = HashSet::new();
        for seed in sample_diverse_seeds(seed_source, MAX_RECOMMENDATION_SEEDS) {
            if let Some(artist_id) = self.resolve_seed_artist_id(seed)
                && seen_seed_artists.insert(artist_id.clone())
            {
                seed_artist_ids.push(artist_id);
            }
        }

        let target_artist_ids = self.expand_similar_artist_ids(&seed_artist_ids);
        let mut groups = Vec::with_capacity(target_artist_ids.len());
        for artist_id in target_artist_ids {
            match self
                .client
                .get_artist_top_songs_limited(&artist_id, TOP_SONGS_PER_ARTIST)
            {
                Ok(songs) if !songs.is_empty() => groups.push(songs),
                Ok(_) => {}
                Err(err) => {
                    warn!("Apple Music top-songs failed for artist {artist_id}: {err:?}");
                }
            }
        }
        interleave_groups(groups)
    }
}

moosync_edk::impl_default_traits!(
    AppleMusic: DatabaseEvents, PlayerEvents, ContextMenu, PlayerProvider
);

impl PreferenceEvents for AppleMusic {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref_args) = req.preference else {
            return Ok(());
        };
        if !is_pref_key(&pref_args.key, MEDIA_USER_TOKEN_KEY) {
            return Ok(());
        }
        let Some(st) = pref_args.value else {
            return Ok(());
        };
        if let Ok(Some(token)) = extract_pref_value::<String>(st, MEDIA_USER_TOKEN_KEY) {
            self.apply_user_token(&token)?;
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

        if let Err(e) = api::delete_secure(MEDIA_USER_TOKEN_KEY) {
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

    /// Generates Apple Music recommendations blending Moosync history seeds and personal picks.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        info!("Get recommendations");
        let logged_in = self.client.has_user_token();
        let storefront = self.client.storefront();
        let has_related = !req.related_songs.is_empty();
        let is_autoplay = req.context == Some(RecommendationContext::Autoplay as i32);
        let limit = resolve_recommendation_limit(req.limit);
        let opts = RecommendationOptions {
            exclude_song_ids: &req.exclude_song_ids,
            exclude_titles_artists: &req.exclude_titles_artists,
            limit,
        };
        let (cache_key, ttl_secs) = if has_related {
            (
                cache_keys::recommendations_history(
                    logged_in,
                    &storefront,
                    &history_fingerprint(&req.related_songs),
                ),
                RECOMMENDATIONS_HISTORY_TTL_SECS,
            )
        } else {
            (
                cache_keys::recommendations_explore(logged_in, &storefront),
                RECOMMENDATIONS_EXPLORE_TTL_SECS,
            )
        };

        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key)
        {
            let filtered =
                RecommendationCollector::filter_cached(cached.songs, &req.related_songs, &opts);
            if !filtered.is_empty() {
                return Ok(RequestedRecommendationsResponse { songs: filtered });
            }
        }

        let analytics_seeds = if has_related {
            Vec::new()
        } else {
            build_analytics_seeds()
        };
        let seed_source: &[Song] = if has_related {
            &req.related_songs
        } else {
            &analytics_seeds
        };

        let history_songs = self.collect_history_seeded_songs(seed_source);
        let personal_songs = if logged_in {
            match self.client.get_personal_recommendations() {
                Ok(songs) => songs,
                Err(err) => {
                    warn!("Apple Music personal recommendations failed: {err:?}");
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };

        let blended = if personal_songs.is_empty() {
            history_songs
        } else if history_songs.is_empty() {
            personal_songs
        } else if is_autoplay || has_related {
            interleave_lists(history_songs, personal_songs)
        } else {
            interleave_lists(personal_songs, history_songs)
        };

        let mut collector = RecommendationCollector::from_request(seed_source, &opts);
        collector.extend_unique(blended);

        let sparse_threshold = (limit / 3).max(5).min(limit);
        if collector.len() < sparse_threshold {
            match self.client.get_charts() {
                Ok(chart_songs) => collector.extend_unique(chart_songs),
                Err(err) => warn!("Apple Music charts fallback failed: {err:?}"),
            }
        }

        let resp = RequestedRecommendationsResponse {
            songs: collector.into_songs(),
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ttl_secs));
        }

        Ok(resp)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("No song provided")?;
        let inner = song.song.ok_or("No inner song provided")?;
        let own_id = extract_own_catalog_id(
            inner.id.as_deref(),
            inner.extension.as_deref(),
            inner.url.as_deref(),
        );
        let artists: Vec<&str> = song
            .artists
            .iter()
            .filter_map(|artist| artist.artist_name.as_deref())
            .collect();
        let fallback_query = if own_id.is_none() {
            build_fallback_search_query(inner.title.as_deref(), &artists)
        } else {
            None
        };

        if !is_online() {
            return Self::load_offline_playback(own_id.as_deref(), fallback_query.as_deref())
                .ok_or_else(|| "Offline and no cached Apple Music playback details found".into());
        }

        if !self.client.has_user_token() {
            return Err("Webplayback resolution failed: not logged in".into());
        }

        let catalog_id = if let Some(id) = own_id {
            id
        } else {
            let query = fallback_query
                .as_deref()
                .ok_or("Cannot resolve non-Apple Music song without title")?;
            let candidates = match self.client.search_catalog_songs(query, 10) {
                Ok(c) => c,
                Err(err) => {
                    if let Some(cached) = Self::load_offline_playback(None, Some(query)) {
                        return Ok(cached);
                    }
                    return Err(err);
                }
            };
            match select_best_fallback_match(
                inner.title.as_deref().unwrap_or_default(),
                &artists,
                song.album.as_ref().and_then(|album| album.album_name.as_deref()),
                inner.duration.as_ref().map(|duration| duration.seconds),
                &candidates,
            ) {
                Some(id) => id,
                None => {
                    return Err("No matching Apple Music track found".into());
                }
            }
        };
        info!("Get playback details for: {}", catalog_id);

        let (url, widevine, duration) = match self.client.get_playback_details(&catalog_id) {
            Ok(details) => details,
            Err(err) => {
                if let Some(cached) =
                    Self::load_offline_playback(Some(&catalog_id), fallback_query.as_deref())
                {
                    return Ok(cached);
                }
                return Err(err);
            }
        };
        if widevine.is_some() {
            info!("Prepared Widevine DRM configuration for {}", catalog_id);
        }

        let resp = PlaybackDetailsRequestedResponse {
            url,
            duration: Some(duration_to_proto(duration.unwrap_or_default())),
            decryption_key: None,
            cache_key: Some(format!("apple_music:{catalog_id}")),
            expires_at: None,
            widevine,
        };
        Self::save_offline_playback(&catalog_id, &resp, fallback_query.as_deref());
        Ok(resp)
    }

    fn custom_request(&self, _req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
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
        prefs: vec![text_input_pref(
            MEDIA_USER_TOKEN_KEY,
            "Media User Token",
            "Apple Music account media-user-token cookie",
            None,
        )],
    }) {
        error!("Failed to register Apple Music preferences: {:?}", e);
    }
    info!("Initialized Apple Music extension");
}
