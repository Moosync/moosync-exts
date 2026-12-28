use std::collections::{HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

use moosync_edk::{
    MoosyncResult,
    api::{
        Accounts, ContextMenu, DatabaseEvents, Extension, PlayerEvents, PlayerProvider,
        PreferenceEvents, Provider, delete_secure, get_cache, get_listening_history,
        get_network_status, get_preference, get_secure, get_top_artists, register_oauth,
        register_user_preference, set_account, set_cache, set_cache_with_ttl, set_secure,
    },
    cache::INFINITE_CACHE_TTL,
    error,
    handler::register_extension,
    info,
    types::{
        AnalyticsQueryOptions, ContextMenuActionRequest, ContextMenuActionResponse,
        ContextMenuReturnType, CustomRequest, CustomRequestResponse, ExtensionAccountDetail,
        GetListeningHistoryRequest, GetNetworkStatusRequest, GetRemoteUrlRequest,
        GetRemoteUrlResponse, GetTopArtistsRequest, Lyrics,
        OauthCallbackRequest, OauthCallbackResponse, PerformAccountLoginRequest,
        PerformAccountLoginResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, PlayerState, PlayerStateChangedRequest,
        PreferenceChangedRequest, PreferenceItem, PreferenceOption, PreferenceType,
        PreferenceValue, RegisterOauthRequest, RegisterUserPreferenceRequest,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedCoverArtRequest, RequestedCoverArtResponse,
        RequestedLyricsRequest, RequestedLyricsResponse, RequestedPlaylistContextMenuRequest,
        RequestedPlaylistContextMenuResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedRecommendationsRequest, RequestedRecommendationsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse,
        RequestedSongContextMenuRequest, RequestedSongContextMenuResponse,
        RequestedSongFromIdRequest, RequestedSongFromIdResponse, ScrobbleRequest, SearchResult,
        SeekedRequest, SetAccountRequest, Song, SongChangedRequest, StatusDot,
        StatusDotColor, StatusDotList, preference_value,
        requested_cover_art_request::Item as CoverItem,
    },
    warn,
};

mod emby_client;
mod jellyfin_client;
mod mapper;
mod url_parser;

use emby_client::EmbyClient;
use jellyfin_client::{DEFAULT_PAGE_LIMIT, JellyfinClient, SavedSession, is_emby_product};
use mapper::{
    AudioQuality, PACKAGE_NAME, is_jellyfin_id, map_duration, map_song, next_offset_token, opt_val,
    parse_offset, strip_item_id,
};

const PREF_STATUS: &str = "jellyfin_status";
const PREF_SERVER_URL: &str = "jellyfin_server_url";
const PREF_USERNAME: &str = "jellyfin_username";
const PREF_PASSWORD: &str = "jellyfin_password";
const PREF_API_KEY: &str = "jellyfin_api_key";
const PREF_MUSIC_LIBRARY: &str = "jellyfin_music_library";
const PREF_AUDIO_QUALITY: &str = "jellyfin_audio_quality";
const PREF_VIRTUAL_PLAYLISTS: &str = "jellyfin_virtual_playlists";
const PREF_PLAYBACK_REPORTING: &str = "jellyfin_playback_reporting";
const PREF_CROSS_PROVIDER_METADATA: &str = "jellyfin_cross_provider_metadata";
const PREF_FALLBACK_PLAYBACK: &str = "jellyfin_fallback_playback";
const SECURE_SESSION_KEY: &str = "jellyfin_session";
const HOUR_SECS: u64 = 3600;
const SEARCH_TTL_SECS: u64 = 7200;
const ARTIST_TTL_SECS: u64 = 86400;
const MAX_RECS: usize = 30;
const MAX_SEEDS: usize = 4;

#[derive(Debug, Clone)]
struct Settings {
    server_url: String,
    username: String,
    password: String,
    api_key: String,
    music_library_id: String,
    audio_quality: AudioQuality,
    virtual_playlists: bool,
    playback_reporting: bool,
    cross_provider_metadata: bool,
    fallback_playback: bool,
}

impl Settings {
    fn active_library_id(&self) -> Option<&str> {
        let id = self.music_library_id.trim();
        (!id.is_empty() && id != "all").then_some(id)
    }
}

#[derive(Debug, Clone)]
struct ActivePlayback {
    item_id: String,
    play_session_id: String,
    is_paused: bool,
    last_position_ticks: u64,
}

struct JellyfinExtension {
    jellyfin: Mutex<JellyfinClient>,
    emby: Mutex<EmbyClient>,
    use_emby: Mutex<bool>,
    settings: Mutex<Settings>,
    playback: Mutex<Option<ActivePlayback>>,
    session_seq: Mutex<u64>,
    attempted_covers: Mutex<HashSet<String>>,
}

impl JellyfinExtension {
    fn new() -> Self {
        let settings = load_settings();
        let session = load_session();
        let is_emby = session.as_ref().is_some_and(|s| s.is_emby);
        let (jf_sess, emby_sess) = if is_emby { (None, session) } else { (session, None) };
        Self {
            jellyfin: Mutex::new(JellyfinClient::new(jf_sess)),
            emby: Mutex::new(EmbyClient::new(emby_sess)),
            use_emby: Mutex::new(is_emby),
            settings: Mutex::new(settings),
            playback: Mutex::new(None),
            session_seq: Mutex::new(0),
            attempted_covers: Mutex::new(HashSet::new()),
        }
    }

    fn with_client<R>(&self, f: impl FnOnce(&JellyfinClient) -> R) -> R {
        if *self.use_emby.lock().unwrap() {
            let guard = self.emby.lock().unwrap();
            f(&guard)
        } else {
            let guard = self.jellyfin.lock().unwrap();
            f(&guard)
        }
    }

    fn with_client_mut<R>(&self, f: impl FnOnce(&mut JellyfinClient) -> R) -> R {
        if *self.use_emby.lock().unwrap() {
            let mut guard = self.emby.lock().unwrap();
            f(&mut guard)
        } else {
            let mut guard = self.jellyfin.lock().unwrap();
            f(&mut guard)
        }
    }

    fn is_online() -> bool {
        match get_network_status(GetNetworkStatusRequest {}) {
            Ok(resp) => resp.is_online,
            Err(err) => {
                error!("Failed to query network status: {:?}", err);
                true
            }
        }
    }

    fn offline_own_key(id: &str, quality: AudioQuality) -> String {
        format!("playback_offline:{id}:{}", quality.as_key())
    }

    fn offline_fallback_key(title: &str, artist: &str, quality: AudioQuality) -> String {
        format!(
            "playback_offline_fallback:{}:{}:{}",
            title.trim().to_lowercase(),
            artist.trim().to_lowercase(),
            quality.as_key()
        )
    }

    fn save_offline_playback(key: &str, resp: &PlaybackDetailsRequestedResponse) {
        if let Err(err) = set_cache_with_ttl(key, resp, Some(INFINITE_CACHE_TTL)) {
            error!("Failed to save offline playback cache for {}: {:?}", key, err);
        }
    }

    fn load_offline_playback(key: &str) -> Option<PlaybackDetailsRequestedResponse> {
        get_cache::<PlaybackDetailsRequestedResponse>(key)
            .ok()
            .flatten()
            .filter(|r| !r.url.is_empty())
    }

    fn cache_scope(&self) -> MoosyncResult<String> {
        self.with_client(|c| {
            let s = c.require_session()?;
            Ok(cache_scope(&s.server_url, &s.user_id))
        })
    }

    fn is_own_song(&self, song: &Song) -> bool {
        let Some(inner) = song.song.as_ref() else { return false };
        inner.id.as_deref().is_some_and(is_jellyfin_id)
            || inner.playback_url.as_ref().is_some_and(|p| is_jellyfin_id(&p.url))
            || inner.extension.as_deref().is_some_and(|e| e.contains("jellyfin"))
    }

    fn sync_account(&self) {
        let (logged_in, username) = self.with_client(|c| match &c.session {
            Some(s) => (true, Some(s.username.clone())),
            None => (false, None),
        });
        let _ = set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "jellyfin".to_string(),
                package_name: PACKAGE_NAME.to_string(),
                name: "Jellyfin / Emby".to_string(),
                bg_color: "#AA5CC3".to_string(),
                icon: String::new(),
                logged_in,
                username,
            }),
        });
    }

    fn status_and_libs(&self) -> (PreferenceItem, Vec<(String, String)>) {
        let settings = self.settings.lock().unwrap().clone();
        self.with_client(|c| {
            let item = match &c.session {
                Some(s) => {
                    let flavor = if s.is_emby { "Emby" } else { "Jellyfin" };
                    let server = s.server_name.as_deref().unwrap_or(&s.server_url);
                    let sub = match s.server_version.as_deref().filter(|v| !v.is_empty()) {
                        Some(v) => format!("Signed in as {} · v{v}", s.username),
                        None => format!("Signed in as {}", s.username),
                    };
                    status_item(&format!("Connected to {server} ({flavor})"), &sub, StatusDotColor::Info)
                }
                None => {
                    let sub = if settings.server_url.trim().is_empty() { "Set Server URL to get started" } else { "Not logged in" };
                    status_item("Disconnected", sub, StatusDotColor::Off)
                }
            };
            (item, c.libraries.clone())
        })
    }

    fn update_status_and_libraries(&self) {
        let (status, libs) = self.status_and_libs();
        let _ = register_user_preference(RegisterUserPreferenceRequest {
            prefs: vec![status, music_library_item(&libs)],
        });
    }

    fn finish_login(&self) {
        let session = self.with_client_mut(|c| {
            if let Err(err) = c.fetch_music_libraries() {
                warn!("Failed to fetch music libraries: {err}");
            }
            c.session.clone()
        });
        save_session(session.as_ref());
        self.sync_account();
        self.update_status_and_libraries();
    }

    fn generate_recommendations(&self, related: &[Song]) -> MoosyncResult<Vec<Song>> {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        let mut seed_ids = Vec::new();

        self.with_client(|client| {
            for song in related {
                let raw_id = song.song.as_ref().and_then(|s| s.id.as_deref()).unwrap_or("");
                if !raw_id.is_empty() && is_jellyfin_id(raw_id) {
                    let clean = strip_item_id(raw_id);
                    seen_ids.insert(clean.clone());
                    if seed_ids.len() < MAX_SEEDS { seed_ids.push(clean); }
                } else {
                    let key = song_key(song);
                    if key != "|" { seen_keys.insert(key); }
                    if seed_ids.len() < MAX_SEEDS {
                        let title = song.song.as_ref().and_then(|s| s.title.as_deref()).unwrap_or("");
                        let artist = song.artists.first().and_then(|a| a.artist_name.as_deref()).unwrap_or("");
                        if !title.is_empty() {
                            if let Ok(Some(found)) = client.find_song(title, artist) {
                                if let Some(id) = found.id.filter(|id| !seed_ids.contains(id)) {
                                    seed_ids.push(id);
                                }
                            }
                        }
                    }
                }
            }
            if related.is_empty() {
                for (title, artist) in analytics_seed_queries().into_iter().take(MAX_SEEDS) {
                    if seed_ids.len() >= MAX_SEEDS { break; }
                    if let Ok(Some(found)) = client.find_song(&title, &artist) {
                        if let Some(id) = found.id.filter(|id| !seed_ids.contains(id)) {
                            seed_ids.push(id);
                        }
                    }
                }
                if let Ok(ids) = client.get_seed_ids(MAX_SEEDS as u64) {
                    for id in ids {
                        if seed_ids.len() < MAX_SEEDS && !seed_ids.contains(&id) { seed_ids.push(id); }
                    }
                }
            }
            let mut results = Vec::new();
            for seed in &seed_ids {
                if results.len() >= MAX_RECS { break; }
                if let Ok(mix) = client.get_instant_mix(seed, 20) {
                    push_unique(&mut results, mix, &mut seen_ids, &mut seen_keys);
                }
            }
            if results.len() < MAX_RECS {
                if let Ok(discovery) = client.get_discovery_songs(MAX_RECS as u64) {
                    push_unique(&mut results, discovery, &mut seen_ids, &mut seen_keys);
                }
            }
            Ok(results)
        })
    }
}

impl Accounts for JellyfinExtension {
    fn perform_account_login(&self, args: PerformAccountLoginRequest) -> MoosyncResult<PerformAccountLoginResponse> {
        if !args.login_status {
            self.with_client_mut(JellyfinClient::logout);
            *self.use_emby.lock().unwrap() = false;
            save_session(None);
            self.sync_account();
            self.update_status_and_libraries();
            return Ok(PerformAccountLoginResponse::default());
        }

        let settings = load_settings();
        *self.settings.lock().unwrap() = settings.clone();
        if settings.server_url.trim().is_empty() {
            return Ok(PerformAccountLoginResponse {
                extra_content: Some("### Configure Jellyfin / Emby Server\n\nEnter your **Server URL** and credentials (or leave Password/API Key blank for Jellyfin Quick Connect).".to_string()),
                ..Default::default()
            });
        }

        let info = self.jellyfin.lock().unwrap().get_public_info(&settings.server_url)?;
        *self.use_emby.lock().unwrap() = is_emby_product(&info);

        if !settings.api_key.trim().is_empty() {
            self.with_client_mut(|c| c.login_api_key(&settings.server_url, &info, settings.api_key.trim(), settings.username.trim()))?;
            self.finish_login();
            return Ok(PerformAccountLoginResponse {
                extra_content: Some("### Connected via API Key\n\nYou are signed in to your server.".to_string()),
                ..Default::default()
            });
        }
        if !settings.username.trim().is_empty() && !settings.password.is_empty() {
            self.with_client_mut(|c| c.login_password(&settings.server_url, &info, settings.username.trim(), &settings.password))?;
            self.finish_login();
            return Ok(PerformAccountLoginResponse {
                extra_content: Some("### Connected\n\nSigned in successfully with username and password.".to_string()),
                ..Default::default()
            });
        }
        match self.jellyfin.lock().unwrap().start_quick_connect(&settings.server_url, &info) {
            Ok((url, code)) => Ok(PerformAccountLoginResponse {
                url,
                device_code: Some(code),
                ..Default::default()
            }),
            Err(_) => Ok(PerformAccountLoginResponse {
                extra_content: Some("### Credentials Required\n\nQuick Connect is not available. Enter your **Username** and **Password**, or an **API Key**.".to_string()),
                ..Default::default()
            }),
        }
    }

    fn oauth_callback(&self, _req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        *self.use_emby.lock().unwrap() = false;
        self.jellyfin.lock().unwrap().complete_quick_connect()?;
        self.finish_login();
        Ok(OauthCallbackResponse { extra_content: None })
    }
}

impl PreferenceEvents for JellyfinExtension {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref) = req.preference else { return Ok(()) };
        let relevant = [
            PREF_SERVER_URL, PREF_USERNAME, PREF_PASSWORD, PREF_API_KEY, PREF_MUSIC_LIBRARY,
            PREF_AUDIO_QUALITY, PREF_VIRTUAL_PLAYLISTS, PREF_PLAYBACK_REPORTING,
            PREF_CROSS_PROVIDER_METADATA, PREF_FALLBACK_PLAYBACK,
        ].iter().any(|k| pref.key == *k || pref.key.strip_suffix(k).is_some_and(|p| p.ends_with(':')));
        if !relevant { return Ok(()); }

        let settings = load_settings();
        let server_changed = self.with_client(|c| {
            c.session.as_ref().is_some_and(|s| {
                !settings.server_url.trim().is_empty()
                    && s.server_url.trim_end_matches('/') != settings.server_url.trim().trim_end_matches('/')
            })
        });
        *self.settings.lock().unwrap() = settings;
        if server_changed {
            self.with_client_mut(|c| { c.session = None; c.libraries.clear(); });
            save_session(None);
            self.sync_account();
        }
        self.update_status_and_libraries();
        Ok(())
    }
}

impl Provider for JellyfinExtension {
    fn requested_search_result(&self, req: RequestedSearchResultRequest) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim().to_string();
        if query.is_empty() { return Ok(RequestedSearchResultResponse::default()); }
        let server_url = self
            .with_client(|c| c.session.as_ref().map(|s| s.server_url.clone()))
            .unwrap_or_else(|| self.settings.lock().unwrap().server_url.clone());
        let query_kind = url_parser::classify_query(&query, &server_url);
        if matches!(
            query_kind,
            url_parser::JellyfinQuery::ForeignUrl | url_parser::JellyfinQuery::UnsupportedServerUrl
        ) {
            return Ok(RequestedSearchResultResponse::default());
        }
        let scope = self.cache_scope()?;
        if let url_parser::JellyfinQuery::ItemId(item_id) = query_kind {
            let key = format!("{scope}:search:url:{}", item_id.to_lowercase());
            if let Ok(Some(c)) = get_cache::<SearchResult>(&key) {
                return Ok(RequestedSearchResultResponse { songs: c.songs, playlists: c.playlists, artists: c.artists, albums: c.albums });
            }
            let res = self.with_client(|c| c.resolve_item_as_search(&item_id))?;
            if !res.songs.is_empty() || !res.albums.is_empty() || !res.artists.is_empty() || !res.playlists.is_empty() {
                let _ = set_cache_with_ttl(&key, &res, Some(SEARCH_TTL_SECS));
            }
            return Ok(RequestedSearchResultResponse { songs: res.songs, playlists: res.playlists, artists: res.artists, albums: res.albums });
        }
        let lib = self.settings.lock().unwrap().active_library_id().map(str::to_string);
        let key = format!("{scope}:search:{}:{}", lib.as_deref().unwrap_or("all"), query.to_lowercase());
        if let Ok(Some(c)) = get_cache::<SearchResult>(&key) {
            return Ok(RequestedSearchResultResponse { songs: c.songs, playlists: c.playlists, artists: c.artists, albums: c.albums });
        }
        let res = self.with_client(|c| c.search(&query, lib.as_deref()))?;
        if !res.songs.is_empty() || !res.albums.is_empty() || !res.artists.is_empty() || !res.playlists.is_empty() {
            let _ = set_cache_with_ttl(&key, &res, Some(SEARCH_TTL_SECS));
        }
        Ok(RequestedSearchResultResponse { songs: res.songs, playlists: res.playlists, artists: res.artists, albums: res.albums })
    }

    fn requested_playlists(&self, req: RequestedPlaylistsRequest) -> MoosyncResult<RequestedPlaylistsResponse> {
        let scope = self.cache_scope()?;
        let include_virtual = self.settings.lock().unwrap().virtual_playlists;
        let key = format!("{scope}:playlists:{include_virtual}");
        if !req.refresh {
            if let Ok(Some(c)) = get_cache::<RequestedPlaylistsResponse>(&key) { return Ok(c); }
        }
        let resp = RequestedPlaylistsResponse { playlists: self.with_client(|c| c.get_playlists(include_virtual))? };
        if !resp.playlists.is_empty() { let _ = set_cache_with_ttl(&key, &resp, Some(HOUR_SECS)); }
        Ok(resp)
    }

    fn requested_playlist_songs(&self, req: RequestedPlaylistSongsRequest) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let id = strip_item_id(&req.id);
        let scope = self.cache_scope()?;
        let epoch = playlist_epoch(&scope, &id);
        let key = format!("{scope}:pl:{id}:e{epoch}:{}", req.page_token.as_deref().unwrap_or("0"));
        if !req.refresh {
            if let Ok(Some(c)) = get_cache::<RequestedPlaylistSongsResponse>(&key) { return Ok(c); }
        }
        let lib = self.settings.lock().unwrap().active_library_id().map(str::to_string);
        let start = parse_offset(req.page_token.as_deref());
        let (songs, total) = self.with_client(|c| c.get_playlist_items(&id, lib.as_deref(), start, DEFAULT_PAGE_LIMIT))?;
        let resp = RequestedPlaylistSongsResponse { next_page_token: next_offset_token(start, songs.len(), total), songs };
        if !resp.songs.is_empty() { let _ = set_cache_with_ttl(&key, &resp, Some(HOUR_SECS)); }
        Ok(resp)
    }

    fn requested_album_songs(&self, req: RequestedAlbumSongsRequest) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.ok_or("No album provided")?;
        let scope = self.cache_scope()?;
        let akey = album.album_id.as_deref().filter(|s| !s.is_empty()).map(strip_item_id).or_else(|| album.album_name.clone()).unwrap_or_default();
        let key = format!("{scope}:alb:{akey}:{}", req.page_token.as_deref().unwrap_or("0"));
        if let Ok(Some(c)) = get_cache::<RequestedAlbumSongsResponse>(&key) { return Ok(c); }
        let start = parse_offset(req.page_token.as_deref());
        let (songs, total) = self.with_client(|c| c.get_album_items(&album, start, DEFAULT_PAGE_LIMIT))?;
        let resp = RequestedAlbumSongsResponse { next_page_token: next_offset_token(start, songs.len(), total), songs };
        if !resp.songs.is_empty() { let _ = set_cache_with_ttl(&key, &resp, Some(ARTIST_TTL_SECS)); }
        Ok(resp)
    }

    fn requested_artist_songs(&self, req: RequestedArtistSongsRequest) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.ok_or("No artist provided")?;
        let scope = self.cache_scope()?;
        let akey = artist.artist_id.as_deref().filter(|s| !s.is_empty()).map(strip_item_id).or_else(|| artist.artist_name.clone()).unwrap_or_default();
        let key = format!("{scope}:art:{akey}:{}", req.page_token.as_deref().unwrap_or("0"));
        if let Ok(Some(c)) = get_cache::<RequestedArtistSongsResponse>(&key) { return Ok(c); }
        let start = parse_offset(req.page_token.as_deref());
        let (songs, total) = self.with_client(|c| c.get_artist_items(&artist, start, DEFAULT_PAGE_LIMIT))?;
        let resp = RequestedArtistSongsResponse { next_page_token: next_offset_token(start, songs.len(), total), songs };
        if !resp.songs.is_empty() { let _ = set_cache_with_ttl(&key, &resp, Some(ARTIST_TTL_SECS)); }
        Ok(resp)
    }

    fn playback_details_requested(&self, req: PlaybackDetailsRequestedRequest) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("No song provided")?;
        let inner = song.song.as_ref().ok_or("No inner song provided")?;
        let settings = self.settings.lock().unwrap().clone();
        let quality = settings.audio_quality;
        let is_ours = self.is_own_song(&song);
        if is_ours {
            let raw = inner.playback_url.as_ref().map(|p| p.url.as_str()).or(inner.id.as_deref()).ok_or("No song id")?;
            let id = strip_item_id(raw);
            let offline_key = Self::offline_own_key(&id, quality);
            let stream_res = self.with_client(|c| c.stream_url(&id, quality));
            match stream_res {
                Ok(url) => {
                    let resp = PlaybackDetailsRequestedResponse {
                        duration: inner.duration.clone(),
                        url,
                        decryption_key: None,
                        expires_at: None,
                        cache_key: Some(format!("jellyfin:{id}:{}", quality.as_key())),
                    };
                    Self::save_offline_playback(&offline_key, &resp);
                    return Ok(resp);
                }
                Err(err) => {
                    if let Some(cached) = Self::load_offline_playback(&offline_key) {
                        return Ok(cached);
                    }
                    return Err(err);
                }
            }
        }

        if !settings.fallback_playback {
            return Err("Not a Jellyfin/Emby song".into());
        }
        let title = inner.title.as_deref().unwrap_or("");
        let artist = song.artists.first().and_then(|a| a.artist_name.as_deref()).unwrap_or("");
        let fallback_key = Self::offline_fallback_key(title, artist, quality);
        if !Self::is_online() {
            return Self::load_offline_playback(&fallback_key)
                .ok_or_else(|| "Offline and no cached Jellyfin/Emby playback details found".into());
        }

        let resolved = self.with_client(|c| {
            let found = c.find_song(title, artist)?.ok_or("Track not found on Jellyfin/Emby")?;
            let id = found.id.ok_or("Matched item missing id")?;
            let duration = map_duration(opt_val(&found.run_time_ticks).and_then(|t| u64::try_from(t).ok())).or_else(|| inner.duration.clone());
            Ok::<_, moosync_edk::MoosyncError>((id.clone(), PlaybackDetailsRequestedResponse {
                duration,
                url: c.stream_url(&id, quality)?,
                decryption_key: None,
                expires_at: None,
                cache_key: Some(format!("jellyfin:{id}:{}", quality.as_key())),
            }))
        });
        match resolved {
            Ok((id, resp)) => {
                Self::save_offline_playback(&Self::offline_own_key(&id, quality), &resp);
                Self::save_offline_playback(&fallback_key, &resp);
                Ok(resp)
            }
            Err(err) => {
                if let Some(cached) = Self::load_offline_playback(&fallback_key) {
                    return Ok(cached);
                }
                Err(err)
            }
        }
    }

    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        if req.request_id.trim().is_empty() { return Err("No request_id provided".into()); }
        let quality = self.settings.lock().unwrap().audio_quality;
        let url = self.with_client(|c| c.stream_url(&req.request_id, quality))?;
        Ok(CustomRequestResponse { mime_type: None, data: None, redirect_url: Some(url) })
    }

    fn requested_song_from_id(&self, req: RequestedSongFromIdRequest) -> MoosyncResult<RequestedSongFromIdResponse> {
        let id = strip_item_id(&req.id);
        let scope = self.cache_scope()?;
        let key = format!("{scope}:song:{id}");
        if let Ok(Some(c)) = get_cache::<Song>(&key) { return Ok(RequestedSongFromIdResponse { song: Some(c) }); }
        let song = self.with_client(|c| {
            let url = c.require_session()?.server_url.clone();
            Ok::<_, moosync_edk::MoosyncError>(map_song(&url, &c.get_item(&id)?))
        })?;
        let _ = set_cache(&key, &song);
        Ok(RequestedSongFromIdResponse { song: Some(song) })
    }

    fn get_remote_url(&self, req: GetRemoteUrlRequest) -> MoosyncResult<GetRemoteUrlResponse> {
        let id = req.song.and_then(|s| s.song).and_then(|i| i.id).ok_or("No song id provided")?;
        Ok(GetRemoteUrlResponse { url: self.with_client(|c| c.remote_url(&id))? })
    }

    fn requested_recommendations(&self, req: RequestedRecommendationsRequest) -> MoosyncResult<RequestedRecommendationsResponse> {
        let scope = self.cache_scope()?;
        let pieces: Vec<&str> = req.related_songs.iter().map(|s| s.song.as_ref().and_then(|i| i.id.as_deref().or(i.title.as_deref())).unwrap_or("")).take(12).collect();
        let fp = if pieces.is_empty() { "explore".to_string() } else { pieces.join(",") };
        let key = format!("{scope}:recs:{fp}");
        if !req.refresh {
            if let Ok(Some(c)) = get_cache::<RequestedRecommendationsResponse>(&key) { return Ok(c); }
        }
        let resp = RequestedRecommendationsResponse { songs: self.generate_recommendations(&req.related_songs)? };
        if !resp.songs.is_empty() { let _ = set_cache_with_ttl(&key, &resp, Some(HOUR_SECS)); }
        Ok(resp)
    }

    fn requested_cover_art(&self, req: RequestedCoverArtRequest) -> MoosyncResult<RequestedCoverArtResponse> {
        let Some(item) = req.item else { return Ok(RequestedCoverArtResponse { cover_urls: Vec::new() }) };
        let Ok(scope) = self.cache_scope() else { return Ok(RequestedCoverArtResponse { cover_urls: Vec::new() }) };
        let (kind, kval, is_ours, search_pair) = match &item {
            CoverItem::Song(song) => {
                let title = song.song.as_ref().and_then(|i| i.title.as_deref()).unwrap_or("");
                let artist = song.artists.first().and_then(|a| a.artist_name.as_deref()).unwrap_or("");
                let ours = self.is_own_song(song);
                let k = if ours { strip_item_id(song.song.as_ref().and_then(|i| i.id.as_deref()).unwrap_or("")) } else { format!("{title}|{artist}").to_lowercase() };
                ("song", k, ours, ("Audio", format!("{title} {artist}")))
            }
            CoverItem::Album(album) => {
                let raw = album.album_id.as_deref().unwrap_or("");
                let name = album.album_name.as_deref().unwrap_or("");
                let ours = is_jellyfin_id(raw) || album.extension.as_deref().is_some_and(|e| e.contains("jellyfin"));
                ("album", if ours { strip_item_id(raw) } else { name.to_lowercase() }, ours, ("MusicAlbum", name.to_string()))
            }
            CoverItem::Artist(artist) => {
                let raw = artist.artist_id.as_deref().unwrap_or("");
                let name = artist.artist_name.as_deref().unwrap_or("");
                let ours = is_jellyfin_id(raw) || artist.extension.as_deref().is_some_and(|e| e.contains("jellyfin"));
                ("artist", if ours { strip_item_id(raw) } else { name.to_lowercase() }, ours, ("MusicArtist", name.to_string()))
            }
        };
        let key = format!("{scope}:cover:{kind}:{kval}");
        if let Ok(Some(c)) = get_cache::<RequestedCoverArtResponse>(&key) { return Ok(c); }
        if !self.attempted_covers.lock().unwrap().insert(key.clone()) {
            return Ok(RequestedCoverArtResponse { cover_urls: Vec::new() });
        }
        let cross = self.settings.lock().unwrap().cross_provider_metadata;
        let urls = self.with_client(|c| {
            if is_ours { c.get_item(&kval).map(|dto| c.cover_art_urls(&dto)).unwrap_or_default() }
            else if cross && !search_pair.1.trim().is_empty() { c.search_cover_art(search_pair.0, search_pair.1.trim()).unwrap_or_default() }
            else { Vec::new() }
        });
        let resp = RequestedCoverArtResponse { cover_urls: urls };
        if !resp.cover_urls.is_empty() { let _ = set_cache(&key, &resp); }
        Ok(resp)
    }

    fn requested_lyrics(&self, req: RequestedLyricsRequest) -> MoosyncResult<RequestedLyricsResponse> {
        let Some(inner) = req.song.as_ref().and_then(|s| s.song.as_ref()) else { return Ok(RequestedLyricsResponse { lyrics: None }) };
        let Ok(scope) = self.cache_scope() else { return Ok(RequestedLyricsResponse { lyrics: None }) };
        let is_ours = self.is_own_song(req.song.as_ref().unwrap());
        let cross = self.settings.lock().unwrap().cross_provider_metadata;
        let item_id = if is_ours {
            strip_item_id(inner.id.as_deref().unwrap_or(""))
        } else if cross {
            let title = inner.title.as_deref().unwrap_or("");
            let artist = req.song.as_ref().unwrap().artists.first().and_then(|a| a.artist_name.as_deref()).unwrap_or("");
            if title.is_empty() { return Ok(RequestedLyricsResponse { lyrics: None }); }
            match self.with_client(|c| c.find_song(title, artist)).ok().flatten().and_then(|i| i.id) {
                Some(id) => id, None => return Ok(RequestedLyricsResponse { lyrics: None }),
            }
        } else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let key = format!("{scope}:lyrics:{item_id}");
        if let Ok(Some(c)) = get_cache::<Lyrics>(&key) { return Ok(RequestedLyricsResponse { lyrics: Some(c) }); }
        let lyrics = if *self.use_emby.lock().unwrap() {
            self.emby.lock().unwrap().get_lyrics(&item_id)?
        } else {
            self.jellyfin.lock().unwrap().get_lyrics(&item_id)?
        };
        if let Some(ref l) = lyrics { let _ = set_cache(&key, l); }
        Ok(RequestedLyricsResponse { lyrics })
    }

    fn scrobble(&self, req: ScrobbleRequest) -> MoosyncResult<()> {
        let Some(song) = req.song else { return Ok(()) };
        if !self.is_own_song(&song) || !self.settings.lock().unwrap().playback_reporting { return Ok(()); }
        if let Some(id) = song.song.and_then(|s| s.id) {
            self.with_client(|c| if c.session.is_some() { c.mark_played(&id) } else { Ok(()) })?;
        }
        Ok(())
    }
}

impl ContextMenu for JellyfinExtension {
    fn requested_song_context_menu(&self, req: RequestedSongContextMenuRequest) -> MoosyncResult<RequestedSongContextMenuResponse> {
        let Some(song) = req.songs.first().and_then(|s| s.song.as_ref()) else { return Ok(RequestedSongContextMenuResponse { menu: None }) };
        let raw_id = song.id.as_deref().unwrap_or("");
        if !is_jellyfin_id(raw_id) && !song.extension.as_deref().is_some_and(|e| e.contains("jellyfin")) {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }
        let item_id = strip_item_id(raw_id);
        let is_fav = self.with_client(|c| {
            if c.session.is_none() || item_id.is_empty() { return None; }
            Some(c.get_item(&item_id).ok().and_then(|i| i.user_data.flatten()).and_then(|u| u.is_favorite).unwrap_or(false))
        });
        let Some(fav) = is_fav else { return Ok(RequestedSongContextMenuResponse { menu: None }) };
        let (name, prefix) = if fav { ("Unfavorite on Jellyfin", "unfav:") } else { ("Favorite on Jellyfin", "fav:") };
        Ok(RequestedSongContextMenuResponse { menu: Some(ContextMenuReturnType { name: name.to_string(), icon: String::new(), action_id: format!("{prefix}{item_id}") }) })
    }

    fn requested_playlist_context_menu(&self, req: RequestedPlaylistContextMenuRequest) -> MoosyncResult<RequestedPlaylistContextMenuResponse> {
        let Some(pl) = req.playlist else { return Ok(RequestedPlaylistContextMenuResponse { menu: None }) };
        let raw_id = pl.playlist_id.as_deref().unwrap_or("");
        if !is_jellyfin_id(raw_id) && !raw_id.starts_with("virtual:") && !pl.extension.as_deref().is_some_and(|e| e.contains("jellyfin")) {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        }
        Ok(RequestedPlaylistContextMenuResponse { menu: Some(ContextMenuReturnType { name: "Refresh Playlist".to_string(), icon: String::new(), action_id: format!("refresh_playlist:{}", strip_item_id(raw_id)) }) })
    }

    fn context_menu_action(&self, req: ContextMenuActionRequest) -> MoosyncResult<ContextMenuActionResponse> {
        let action = req.action_id.trim();
        if let Some(id) = action.strip_prefix("fav:") {
            self.with_client(|c| c.set_favorite(id, true))?;
        } else if let Some(id) = action.strip_prefix("unfav:") {
            self.with_client(|c| c.set_favorite(id, false))?;
        } else if let Some(id) = action.strip_prefix("refresh_playlist:") {
            if let Ok(scope) = self.cache_scope() {
                let next = playlist_epoch(&scope, id) + 1;
                let _ = set_cache(&format!("{scope}:pl_epoch:{id}"), &next);
            }
        }
        Ok(ContextMenuActionResponse {})
    }
}

impl PlayerEvents for JellyfinExtension {
    fn song_changed(&self, req: SongChangedRequest) -> MoosyncResult<()> {
        let prev = self.playback.lock().unwrap().take();
        let settings = self.settings.lock().unwrap().clone();
        if !settings.playback_reporting { return Ok(()); }
        self.with_client(|c| {
            if c.session.is_none() { return; }
            if let Some(p) = prev {
                if let Err(err) = c.report_playback_stopped(&p.item_id, &p.play_session_id, p.last_position_ticks) {
                    warn!("Failed to report playback stopped: {err}");
                }
            }
            let Some(song) = req.song.and_then(|s| s.song) else { return };
            let raw = song.id.unwrap_or_default();
            if !is_jellyfin_id(&raw) && !song.extension.as_deref().is_some_and(|e| e.contains("jellyfin")) { return; }
            let item_id = strip_item_id(&raw);
            if item_id.is_empty() { return; }
            let mut seq = self.session_seq.lock().unwrap();
            *seq += 1;
            let play_session_id = format!("moosync-jf-{}", *seq);
            if let Err(err) = c.report_playback_start(&item_id, &play_session_id, settings.audio_quality) {
                warn!("Failed to report playback start: {err}");
            }
            *self.playback.lock().unwrap() = Some(ActivePlayback { item_id, play_session_id, is_paused: false, last_position_ticks: 0 });
        });
        Ok(())
    }

    fn player_state_changed(&self, req: PlayerStateChangedRequest) -> MoosyncResult<()> {
        if !self.settings.lock().unwrap().playback_reporting { return Ok(()); }
        let state = PlayerState::try_from(req.state).unwrap_or(PlayerState::Stopped);
        self.with_client(|c| {
            if c.session.is_none() { return; }
            let mut guard = self.playback.lock().unwrap();
            let Some(pb) = guard.as_mut() else { return };
            match state {
                PlayerState::Playing | PlayerState::Paused => {
                    pb.is_paused = matches!(state, PlayerState::Paused);
                    if let Err(err) = c.report_playback_progress(&pb.item_id, &pb.play_session_id, pb.last_position_ticks, pb.is_paused) {
                        warn!("Failed to report playback progress: {err}");
                    }
                }
                PlayerState::Ended | PlayerState::Stopped => {
                    let ended = pb.clone();
                    *guard = None;
                    if let Err(err) = c.report_playback_stopped(&ended.item_id, &ended.play_session_id, ended.last_position_ticks) {
                        warn!("Failed to report playback stopped: {err}");
                    }
                }
                _ => {}
            }
        });
        Ok(())
    }

    fn seeked(&self, req: SeekedRequest) -> MoosyncResult<()> {
        if !self.settings.lock().unwrap().playback_reporting { return Ok(()); }
        self.with_client(|c| {
            if c.session.is_none() { return; }
            let mut guard = self.playback.lock().unwrap();
            let Some(pb) = guard.as_mut() else { return };
            pb.last_position_ticks = mapper::secs_to_ticks(req.position);
            if let Err(err) = c.report_playback_progress(&pb.item_id, &pb.play_session_id, pb.last_position_ticks, pb.is_paused) {
                warn!("Failed to report playback seek: {err}");
            }
        });
        Ok(())
    }
}

impl DatabaseEvents for JellyfinExtension {}
impl PlayerProvider for JellyfinExtension {}
impl Extension for JellyfinExtension {}

fn cache_scope(server_url: &str, user_id: &str) -> String {
    let mut hasher = DefaultHasher::new();
    server_url.trim_end_matches('/').hash(&mut hasher);
    user_id.hash(&mut hasher);
    format!("jf:{:016x}", hasher.finish())
}

fn playlist_epoch(scope: &str, playlist_id: &str) -> u64 {
    get_cache::<u64>(&format!("{scope}:pl_epoch:{playlist_id}"))
        .ok()
        .flatten()
        .unwrap_or(0)
}

fn song_key(song: &Song) -> String {
    let title = song.song.as_ref().and_then(|s| s.title.as_deref()).unwrap_or("").trim().to_lowercase();
    let artist = song.artists.first().and_then(|a| a.artist_name.as_deref()).unwrap_or("").trim().to_lowercase();
    format!("{title}|{artist}")
}

fn push_unique(out: &mut Vec<Song>, items: Vec<Song>, seen_ids: &mut HashSet<String>, seen_keys: &mut HashSet<String>) {
    for song in items {
        if out.len() >= MAX_RECS { break; }
        let id = song.song.as_ref().and_then(|s| s.id.as_deref()).map(strip_item_id).unwrap_or_default();
        let key = song_key(&song);
        if (!id.is_empty() && seen_ids.contains(&id)) || (key != "|" && seen_keys.contains(&key)) {
            continue;
        }
        if !id.is_empty() { seen_ids.insert(id); }
        if key != "|" { seen_keys.insert(key); }
        out.push(song);
    }
}

fn analytics_seed_queries() -> Vec<(String, String)> {
    let mut queries = Vec::new();
    if let Ok(history) = get_listening_history(GetListeningHistoryRequest { options: Some(AnalyticsQueryOptions { limit: Some(10), ..Default::default() }) }) {
        for entry in history.entries.into_iter().filter(|e| !e.skipped) {
            if let Some(song) = entry.song {
                let title = song.song.as_ref().and_then(|s| s.title.as_deref()).unwrap_or("").trim();
                let artist = song.artists.first().and_then(|a| a.artist_name.as_deref()).unwrap_or("").trim();
                if !title.is_empty() { queries.push((title.to_string(), artist.to_string())); }
            }
        }
    }
    if queries.len() < MAX_SEEDS {
        if let Ok(top) = get_top_artists(GetTopArtistsRequest { options: Some(AnalyticsQueryOptions { limit: Some(4), ..Default::default() }) }) {
            for a in top.artists {
                let name = a.artist_name.trim();
                if !name.is_empty() { queries.push((name.to_string(), String::new())); }
            }
        }
    }
    queries
}

fn status_item(title: &str, subtitle: &str, color: StatusDotColor) -> PreferenceItem {
    PreferenceItem {
        id: PREF_STATUS.to_string(),
        pref_type: PreferenceType::StatusGroup as i32,
        title: "Connection Status".to_string(),
        subtitle: "Jellyfin / Emby server connection status".to_string(),
        value: Some(PreferenceValue { value: Some(preference_value::Value::StatusList(StatusDotList { values: vec![StatusDot { title: title.to_string(), subtitle: subtitle.to_string(), color: color as i32 }] })) }),
        ..Default::default()
    }
}

fn music_library_item(libraries: &[(String, String)]) -> PreferenceItem {
    let mut options = vec![PreferenceOption { id: "all".to_string(), label: "All Music Libraries".to_string() }];
    options.extend(libraries.iter().map(|(id, name)| PreferenceOption { id: id.clone(), label: name.clone() }));
    PreferenceItem {
        id: PREF_MUSIC_LIBRARY.to_string(),
        pref_type: PreferenceType::DropdownGroup as i32,
        title: "Music Library".to_string(),
        subtitle: "Limit browsing and search to a specific music library".to_string(),
        options,
        default: Some(PreferenceValue { value: Some(preference_value::Value::StringValue("all".to_string())) }),
        ..Default::default()
    }
}

fn register_prefs(status: PreferenceItem, libs: &[(String, String)]) -> MoosyncResult<()> {
    let text = |id: &str, title: &str, sub: &str, ph: Option<&str>| PreferenceItem {
        id: id.to_string(), pref_type: PreferenceType::TextInputGroup as i32,
        title: title.to_string(), subtitle: sub.to_string(), placeholder: ph.map(str::to_string), ..Default::default()
    };
    let toggle = |id: &str, title: &str, sub: &str, def: bool| PreferenceItem {
        id: id.to_string(), pref_type: PreferenceType::ToggleGroup as i32, title: title.to_string(), subtitle: sub.to_string(),
        default: Some(PreferenceValue { value: Some(preference_value::Value::BoolValue(def)) }), ..Default::default()
    };
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            status,
            text(PREF_SERVER_URL, "Server URL", "URL to your Jellyfin or Emby server (e.g. https://music.example.com)", Some("http://localhost:8096")),
            text(PREF_USERNAME, "Username", "Account username (or target user when using an API key)", None),
            text(PREF_PASSWORD, "Password", "Password (leave blank to use Quick Connect or API key)", None),
            text(PREF_API_KEY, "API Key", "Optional API key (alternative to password or Quick Connect)", None),
            music_library_item(libs),
            PreferenceItem {
                id: PREF_AUDIO_QUALITY.to_string(), pref_type: PreferenceType::DropdownGroup as i32,
                title: "Audio Quality".to_string(), subtitle: "Direct play original audio or transcode to MP3".to_string(),
                options: vec![
                    PreferenceOption { id: "original".to_string(), label: "Original (Direct Play)".to_string() },
                    PreferenceOption { id: "320".to_string(), label: "320 kbps MP3".to_string() },
                    PreferenceOption { id: "192".to_string(), label: "192 kbps MP3".to_string() },
                    PreferenceOption { id: "128".to_string(), label: "128 kbps MP3".to_string() },
                ],
                default: Some(PreferenceValue { value: Some(preference_value::Value::StringValue("original".to_string())) }),
                ..Default::default()
            },
            toggle(PREF_VIRTUAL_PLAYLISTS, "Virtual Playlists", "Include All Songs, Favorites, Recently Added, and Most Played", true),
            toggle(PREF_PLAYBACK_REPORTING, "Playback Reporting & Scrobble", "Report now-playing state, progress, and played items to the server", true),
            toggle(PREF_CROSS_PROVIDER_METADATA, "Cross-Provider Cover Art & Lyrics", "Search your server for cover art and lyrics on non-Jellyfin tracks", true),
            toggle(PREF_FALLBACK_PLAYBACK, "Fallback Playback Resolution", "Match non-Jellyfin tracks by title and artist for playback", false),
        ],
    })?;
    Ok(())
}

fn secure_str(key: &str) -> Option<String> {
    get_secure::<String>(key).ok().flatten().filter(|s| !s.is_empty())
}

fn pref_str(key: &str) -> String {
    get_preference::<String>(key).ok().flatten().unwrap_or_default()
}

fn pref_bool(key: &str, default: bool) -> bool {
    if let Ok(Some(b)) = get_preference::<bool>(key) {
        return b;
    }
    match get_preference::<String>(key)
        .ok()
        .flatten()
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("true" | "1" | "yes") => true,
        Some("false" | "0" | "no") => false,
        _ => default,
    }
}

fn load_settings() -> Settings {
    let server_url = pref_str(PREF_SERVER_URL);
    let username = pref_str(PREF_USERNAME);
    let password = secure_str(PREF_PASSWORD).unwrap_or_else(|| pref_str(PREF_PASSWORD));
    let api_key = secure_str(PREF_API_KEY).unwrap_or_else(|| pref_str(PREF_API_KEY));
    let lib = pref_str(PREF_MUSIC_LIBRARY);
    Settings {
        server_url,
        username,
        password,
        api_key,
        music_library_id: if lib.is_empty() { "all".to_string() } else { lib },
        audio_quality: AudioQuality::from_pref(&pref_str(PREF_AUDIO_QUALITY)),
        virtual_playlists: pref_bool(PREF_VIRTUAL_PLAYLISTS, true),
        playback_reporting: pref_bool(PREF_PLAYBACK_REPORTING, true),
        cross_provider_metadata: pref_bool(PREF_CROSS_PROVIDER_METADATA, true),
        fallback_playback: pref_bool(PREF_FALLBACK_PLAYBACK, false),
    }
}

fn load_session() -> Option<SavedSession> {
    match get_secure::<SavedSession>(SECURE_SESSION_KEY) {
        Ok(s) => s,
        Err(err) => { error!("Failed to parse saved session: {err}"); None }
    }
}

fn save_session(session: Option<&SavedSession>) {
    let res = match session {
        Some(s) => set_secure(SECURE_SESSION_KEY, s),
        None => delete_secure(SECURE_SESSION_KEY),
    };
    if let Err(err) = res {
        error!("Failed to save session: {err}");
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing Jellyfin/Emby Rust extension");
    let extension = JellyfinExtension::new();
    extension.with_client_mut(|c| {
        if c.session.is_some() { let _ = c.fetch_music_libraries(); }
    });
    let (status, libs) = extension.status_and_libs();
    extension.sync_account();
    register_extension(Box::new(extension)).unwrap();
    let _ = register_prefs(status, &libs);
    let _ = register_oauth(RegisterOauthRequest { url: "jellyfinquickconnect".to_string() });
    info!("Initialized Jellyfin/Emby Rust extension");
}

fn main() {}
