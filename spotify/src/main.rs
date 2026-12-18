use std::sync::{Arc, Mutex};

use crate::{
    api::{ApiClient, SpotifyConfig, TokenHolder},
    guidance::{
        MISSING_CREDENTIALS_INSTRUCTIONS, PairingOutcome, is_hash_mismatch_error,
        pairing_extra_content,
    },
    soloist::SoloistPlayer,
    spotapi::SpotApi,
    utils::{Pagination, cast_prefdata, parse_next_page_token, serde_to_google_value},
};
use futures::executor::block_on;
use moosync_edk::{
    api::{
        get_analytics, get_listening_history, get_preference, get_secure, get_top_artists,
        register_oauth, register_user_preference, set_account, set_secure, Accounts, ContextMenu,
        DatabaseEvents, Extension, PlayerEvents, PlayerProvider, PreferenceEvents, Provider,
    },
    cache::{get_cache, set_cache, set_cache_with_ttl},
    error,
    handler::register_extension,
    info,
    types::{
        preference_value, AnalyticsQueryOptions, Artist, CanPlayRequest, CanPlayResponse,
        CustomRequest, CustomRequestResponse, ExtensionAccountDetail, GetAnalyticsRequest,
        GetListeningHistoryRequest, GetPreferenceRequest, GetSecureRequest, GetTopArtistsRequest,
        InnerSong, OauthCallbackRequest,
        OauthCallbackResponse, PerformAccountLoginRequest, PerformAccountLoginResponse,
        PlayerLoadTrackRequest, PlayerLoadTrackResponse, PlayerPauseRequest, PlayerPauseResponse,
        PlayerPlayRequest, PlayerPlayResponse, PlayerQueueNextTrackRequest,
        PlayerQueueNextTrackResponse, PlayerSeekRequest, PlayerSeekResponse,
        PlayerSetAudioConfigRequest, PlayerSetAudioConfigResponse, PlayerSetVolumeRequest,
        PlayerSetVolumeResponse, PlayerStopRequest, PlayerStopResponse,
        Playlist, PreferenceChangedRequest, PreferenceData, PreferenceItem, PreferenceType,
        PreferenceValue, RegisterOauthRequest, RegisterUserPreferenceRequest,
        RequestedAlbumSongsRequest,
        RequestedAlbumSongsResponse, RequestedArtistSongsRequest, RequestedArtistSongsResponse,
        RequestedPlaylistSongsRequest, RequestedPlaylistSongsResponse, RequestedPlaylistsRequest,
        RequestedPlaylistsResponse, RequestedRecommendationsRequest,
        RequestedRecommendationsResponse, RequestedSearchResultRequest,
        RequestedSearchResultResponse, RequestedSongFromIdRequest, RequestedSongFromIdResponse,
        SetAccountRequest, SetSecureRequest, Song,
    },
    warn, MoosyncResult,
};

mod api;
mod cache_keys;
mod errors;
mod guidance;
mod recommendations_helper;
mod soloist;
mod spotapi;
mod spotapi_helpers;
mod utils;

struct SpotifyExtension {
    api_client: Mutex<Option<ApiClient>>,
    spotapi: SpotApi,
    soloist_player: Arc<SoloistPlayer>,
}

fn register_prefs(status_item: PreferenceItem) -> MoosyncResult<()> {
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            status_item,
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Client ID".into(),
                id: "client_id".into(),
                subtitle: "Client ID for Spotify".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Client Secret".into(),
                id: "client_secret".into(),
                subtitle: "Client Secret for Spotify".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Soloist API Key".into(),
                id: "soloist_api_key".into(),
                subtitle: "Spotify Soloist API Key for playback".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Soloist WebSocket Port".into(),
                id: "soloist_ws_port".into(),
                subtitle: "WebSocket port for Spotify Soloist (default: 9090)".into(),
                value: Some(PreferenceValue {
                    value: Some(preference_value::Value::StringValue("9090".into())),
                }),
                default: Some(PreferenceValue {
                    value: Some(preference_value::Value::StringValue("9090".into())),
                }),
                ..Default::default()
            },
        ],
    })?;

    Ok(())
}

impl SpotifyExtension {
    pub fn new() -> Self {
        let soloist_player = Arc::new(SoloistPlayer::new());
        let mut client = Self {
            api_client: Mutex::new(None),
            spotapi: SpotApi::new(),
            soloist_player,
        };
        client.create_client_if_possible();
        client.set_client_tokens();
        client.init_soloist_port();
        client.sync_account();
        client.ensure_soloist_pairing();
        client
    }

    fn ensure_soloist_pairing(&self) -> PairingOutcome {
        if !self.is_premium() {
            self.soloist_player
                .set_status(soloist::SoloistStatus::Inactive(
                    "Spotify Premium required".into(),
                ));
            return PairingOutcome::NotPremium;
        }
        let soloist_api_key = self.get_soloist_api_key();
        if soloist_api_key.is_empty() {
            self.soloist_player
                .set_status(soloist::SoloistStatus::Inactive(
                    "Soloist API Key not configured".into(),
                ));
            return PairingOutcome::MissingApiKey;
        }
        if self.soloist_player.is_paired() {
            if let Err(e) = self.soloist_player.start_soloist(true, &soloist_api_key) {
                warn!("Failed to start soloist daemon: {}", e);
                let err_msg = e.to_string();
                self.soloist_player
                    .set_status(soloist::SoloistStatus::Error(err_msg.clone()));
                if is_hash_mismatch_error(&err_msg) {
                    return PairingOutcome::HashMismatch(err_msg);
                }
                return PairingOutcome::SpawnFailed(err_msg);
            }
            self.update_soloist_status();
            return PairingOutcome::AlreadyPaired;
        }
        if let Err(e) = self.soloist_player.start_pairing_mode(true, &soloist_api_key) {
            warn!("Failed to start soloist pairing mode: {}", e);
            let err_msg = e.to_string();
            self.soloist_player
                .set_status(soloist::SoloistStatus::Error(err_msg.clone()));
            if is_hash_mismatch_error(&err_msg) {
                return PairingOutcome::HashMismatch(err_msg);
            }
            return PairingOutcome::SpawnFailed(err_msg);
        }
        self.update_soloist_status();
        PairingOutcome::Spawned
    }

    fn update_soloist_status(&self) {
        let _ = register_user_preference(RegisterUserPreferenceRequest {
            prefs: vec![self.soloist_player.status_preference_item()],
        });
    }

    fn init_soloist_port(&self) {
        let port = self.get_soloist_port();
        self.soloist_player.set_port(port);
    }

    fn create_client_if_possible(&mut self) {
        let config = self.get_config();
        match config {
            Ok(config) => {
                self.api_client = Mutex::new(Some(ApiClient::new(config)));
            }
            Err(e) => error!("Could not create api client: {}", e),
        }
    }

    fn refresh_api_client(&self) {
        if let Ok(config) = self.get_config() {
            *self.api_client.lock().unwrap() = Some(ApiClient::new(config));
            self.set_client_tokens();
        } else {
            *self.api_client.lock().unwrap() = None;
        }
    }

    fn set_client_tokens(&self) {
        let tokens = self.get_tokens();
        match tokens {
            Ok(tokens) => {
                let mut api_client = self.api_client.lock().unwrap();
                if let Some(api_client) = api_client.as_mut() {
                    block_on(api_client.set_tokens(tokens));
                }
            }
            Err(e) => warn!(
                "No auth tokens set. This is fine if you wern't logged in before. {}",
                e
            ),
        }
    }

    fn get_config_value(&self, key: &str) -> MoosyncResult<Option<String>> {
        let resp_secure = get_secure(GetSecureRequest {
            data: Some(PreferenceData {
                key: key.into(),
                ..Default::default()
            }),
        })?;
        if let Some(val) = resp_secure
            .data
            .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
        {
            if !val.is_empty() {
                return Ok(Some(val));
            }
        }
        let resp_pref = get_preference(GetPreferenceRequest {
            data: Some(PreferenceData {
                key: key.into(),
                ..Default::default()
            }),
        })?;
        Ok(resp_pref
            .data
            .and_then(|d| cast_prefdata::<String>(d).ok().flatten()))
    }

    fn get_config(&self) -> MoosyncResult<SpotifyConfig> {
        let client_secret = self.get_config_value("client_secret")?;
        let client_id = self.get_config_value("client_id")?;

        if let (Some(client_secret), Some(client_id)) = (client_secret, client_id) {
            return Ok(SpotifyConfig {
                client_secret,
                client_id,
                redirect_uri: "https://moosync.app/spotify",
                scopes: vec![
                    "playlist-read-private",
                    "user-top-read",
                    "user-library-read",
                    "user-read-private",
                ],
            });
        }

        Err("Config not found".into())
    }

    fn get_tokens(&self) -> MoosyncResult<Option<TokenHolder>> {
        let resp = get_secure(GetSecureRequest {
            data: Some(PreferenceData {
                key: "tokens".into(),
                ..Default::default()
            }),
        })?;
        let tokens: Option<TokenHolder> = resp.data.and_then(|d| cast_prefdata(d).ok().flatten());

        Ok(tokens)
    }

    fn get_soloist_api_key(&self) -> String {
        let secure_resp = get_secure(GetSecureRequest {
            data: Some(PreferenceData {
                key: "soloist_api_key".into(),
                ..Default::default()
            }),
        });
        if let Ok(resp) = secure_resp {
            if let Some(key) = resp.data.and_then(|d| cast_prefdata::<String>(d).ok().flatten()) {
                if !key.is_empty() {
                    return key;
                }
            }
        }

        let resp = get_preference(GetPreferenceRequest {
            data: Some(PreferenceData {
                key: "soloist_api_key".into(),
                ..Default::default()
            }),
        });
        resp.ok()
            .and_then(|r| r.data)
            .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
            .unwrap_or_default()
    }

    fn get_soloist_port(&self) -> u16 {
        let resp = get_preference(GetPreferenceRequest {
            data: Some(PreferenceData {
                key: "soloist_ws_port".into(),
                ..Default::default()
            }),
        });
        resp.ok()
            .and_then(|r| r.data)
            .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(9090)
    }

    fn is_premium(&self) -> bool {
        let api_client = self.api_client.lock().unwrap();
        api_client.as_ref().map(|c| c.is_premium()).unwrap_or(false)
    }

    fn is_logged_in(&self) -> bool {
        let api_client = self.api_client.lock().unwrap();
        api_client
            .as_ref()
            .is_some_and(|client| client.get_tokens().is_some())
    }
}

impl PlayerEvents for SpotifyExtension {}

impl PlayerProvider for SpotifyExtension {
    fn can_play(&self, req: CanPlayRequest) -> MoosyncResult<CanPlayResponse> {
        info!("can_play called for src: {}", req.src);
        let is_spotify = req.src.starts_with("app.moosync.spotify:")
            || req.src.starts_with("spotify:track:")
            || req
                .song
                .as_ref()
                .and_then(|s| s.song.as_ref())
                .and_then(|i| i.id.as_deref())
                .map(|id| id.starts_with("app.moosync.spotify:"))
                .unwrap_or(false);

        if !is_spotify {
            info!("can_play: not a spotify track");
            return Ok(CanPlayResponse { can_play: false });
        }

        let is_premium = self.is_premium();
        if !is_premium {
            warn!("can_play: user is not premium");
            return Ok(CanPlayResponse { can_play: false });
        }

        if !self.soloist_player.is_paired() {
            let api_key = self.get_soloist_api_key();
            let paired = self.soloist_player.poll_pairing_status().unwrap_or(false);
            if paired {
                if let Err(err) = self.soloist_player.start_soloist(is_premium, &api_key) {
                    error!("start_soloist failed: {}", err);
                }
            } else if let Err(err) = self.soloist_player.start_pairing_mode(is_premium, &api_key) {
                error!("start_pairing_mode failed: {}", err);
            }
            self.update_soloist_status();
            return Ok(CanPlayResponse { can_play: paired });
        }

        Ok(CanPlayResponse { can_play: true })
    }

    fn player_load_track(
        &self,
        req: PlayerLoadTrackRequest,
    ) -> MoosyncResult<PlayerLoadTrackResponse> {
        let is_premium = self.is_premium();
        let api_key = self.get_soloist_api_key();
        self.soloist_player.start_soloist(is_premium, &api_key)?;
        self.soloist_player
            .load_track(&req.src, req.song.as_ref())?;
        Ok(PlayerLoadTrackResponse {})
    }

    fn player_play(&self, _req: PlayerPlayRequest) -> MoosyncResult<PlayerPlayResponse> {
        self.soloist_player.play()?;
        Ok(PlayerPlayResponse {})
    }

    fn player_pause(&self, _req: PlayerPauseRequest) -> MoosyncResult<PlayerPauseResponse> {
        self.soloist_player.pause()?;
        Ok(PlayerPauseResponse {})
    }

    fn player_stop(&self, _req: PlayerStopRequest) -> MoosyncResult<PlayerStopResponse> {
        self.soloist_player.stop()?;
        Ok(PlayerStopResponse {})
    }

    fn player_seek(&self, req: PlayerSeekRequest) -> MoosyncResult<PlayerSeekResponse> {
        self.soloist_player.seek(req.position)?;
        Ok(PlayerSeekResponse {})
    }

    fn player_set_volume(
        &self,
        req: PlayerSetVolumeRequest,
    ) -> MoosyncResult<PlayerSetVolumeResponse> {
        self.soloist_player.set_volume(req.volume)?;
        Ok(PlayerSetVolumeResponse {})
    }

    fn player_set_audio_config(
        &self,
        req: PlayerSetAudioConfigRequest,
    ) -> MoosyncResult<PlayerSetAudioConfigResponse> {
        self.soloist_player.set_audio_config(req.gapless_enabled);
        Ok(PlayerSetAudioConfigResponse {})
    }

    fn player_queue_next_track(
        &self,
        req: PlayerQueueNextTrackRequest,
    ) -> MoosyncResult<PlayerQueueNextTrackResponse> {
        let queued = self
            .soloist_player
            .queue_next_track(&req.src, req.song.as_ref())?;
        Ok(PlayerQueueNextTrackResponse { queued })
    }
}

impl Provider for SpotifyExtension {
    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.unwrap();
        let next_page_token = req.page_token;
        let album_id = album.album_id.as_deref().unwrap_or_default();
        let cache_key = cache_keys::album_songs(album_id, next_page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let pagination = parse_next_page_token(next_page_token);
        let res = if self.is_logged_in() {
            let api_res = {
                let api_client = self.api_client.lock().unwrap();
                api_client
                    .as_ref()
                    .map(|c| block_on(c.get_album_content(album.clone(), pagination.clone())))
            };
            match api_res {
                Some(Ok(ok)) => ok,
                _ => block_on(self.spotapi.get_album_content(album, pagination))?,
            }
        } else {
            block_on(self.spotapi.get_album_content(album, pagination))?
        };

        let token_str: Option<String> = res.1.try_into().ok();
        let response = RequestedAlbumSongsResponse {
            songs: res.0,
            next_page_token: token_str,
        };
        let _ = set_cache(&cache_key, &response);
        Ok(response)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let id = req.id;
        let next_page_token = req.page_token;
        let cache_key = cache_keys::playlist_songs(&id, next_page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let playlist = Playlist {
            playlist_id: Some(id),
            ..Default::default()
        };
        let pagination = parse_next_page_token(next_page_token);
        let res = if self.is_logged_in() {
            let api_res = {
                let api_client = self.api_client.lock().unwrap();
                api_client
                    .as_ref()
                    .map(|c| block_on(c.get_playlist_content(playlist.clone(), pagination.clone())))
            };
            match api_res {
                Some(Ok(ok)) => ok,
                _ => block_on(self.spotapi.get_playlist_content(playlist, pagination))?,
            }
        } else {
            block_on(self.spotapi.get_playlist_content(playlist, pagination))?
        };

        let token_str: Option<String> = res.1.try_into().ok();
        let response = RequestedPlaylistSongsResponse {
            songs: res.0,
            next_page_token: token_str,
        };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(3600));
        Ok(response)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.unwrap();
        let next_page_token = req.page_token;
        let artist_id = artist.artist_id.as_deref().unwrap_or_default();
        let cache_key = cache_keys::artist_songs(artist_id, next_page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let pagination = parse_next_page_token(next_page_token);
        let res = if self.is_logged_in() {
            let api_res = {
                let api_client = self.api_client.lock().unwrap();
                api_client
                    .as_ref()
                    .map(|c| block_on(c.get_artist_content(artist.clone(), pagination.clone())))
            };
            match api_res {
                Some(Ok(ok)) => ok,
                _ => block_on(self.spotapi.get_artist_content(artist, pagination))?,
            }
        } else {
            block_on(self.spotapi.get_artist_content(artist, pagination))?
        };

        let token_str: Option<String> = res.1.try_into().ok();
        let response = RequestedArtistSongsResponse {
            songs: res.0,
            next_page_token: token_str,
        };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(86400));
        Ok(response)
    }

    fn requested_playlists(&self, _: RequestedPlaylistsRequest) -> MoosyncResult<RequestedPlaylistsResponse> {
        if !self.is_logged_in() {
            return Err("Not logged in".into());
        }

        let cache_key = cache_keys::user_playlists();
        if let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key) {
            return Ok(cached);
        }

        let api_client = self.api_client.lock().unwrap();
        if let Some(api_client) = api_client.as_ref() {
            let mut all_playlists = vec![];
            let mut pagination = Pagination::default();

            loop {
                let (mut playlists, next_page) =
                    block_on(api_client.fetch_user_playlists(pagination))?;

                let fetched_count = playlists.len();
                all_playlists.append(&mut playlists);

                if fetched_count == 0 || fetched_count < next_page.limit as usize {
                    break;
                }

                pagination = next_page;
            }

            let res = RequestedPlaylistsResponse {
                playlists: all_playlists,
            };
            let _ = set_cache_with_ttl(&cache_key, &res, Some(3600));

            return Ok(res);
        }
        Err("Not logged in".into())
    }

    fn requested_song_from_id(&self, req: RequestedSongFromIdRequest) -> MoosyncResult<RequestedSongFromIdResponse> {
        let id = req.id;
        let cache_key = cache_keys::song(&id);
        if let Ok(Some(cached)) = get_cache::<Song>(&cache_key) {
            return Ok(RequestedSongFromIdResponse {
                song: Some(cached),
            });
        }

        let song = if self.is_logged_in() {
            let api_res = {
                let api_client = self.api_client.lock().unwrap();
                api_client.as_ref().map(|c| block_on(c.song_from_id(id.clone())))
            };
            match api_res {
                Some(Ok(song)) => song,
                _ => block_on(self.spotapi.song_from_id(id))?,
            }
        } else {
            block_on(self.spotapi.song_from_id(id))?
        };
        let _ = set_cache(&cache_key, &song);
        Ok(RequestedSongFromIdResponse { song: Some(song) })
    }

    fn requested_search_result(&self, req: RequestedSearchResultRequest) -> MoosyncResult<RequestedSearchResultResponse> {
        let term = req.query;
        let cache_key = cache_keys::search(&term);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let results = if self.is_logged_in() {
            let api_res = {
                let api_client = self.api_client.lock().unwrap();
                api_client.as_ref().map(|c| block_on(c.search(term.clone())))
            };
            match api_res {
                Some(Ok(ok))
                    if !ok.songs.is_empty()
                        || !ok.albums.is_empty()
                        || !ok.artists.is_empty()
                        || !ok.playlists.is_empty() =>
                {
                    ok
                }
                Some(Ok(empty_res)) => block_on(self.spotapi.search(term)).unwrap_or(empty_res),
                _ => block_on(self.spotapi.search(term))?,
            }
        } else {
            block_on(self.spotapi.search(term))?
        };
        let res = RequestedSearchResultResponse {
            songs: results.songs,
            albums: results.albums,
            artists: results.artists,
            playlists: results.playlists,
        };
        if !res.songs.is_empty()
            || !res.albums.is_empty()
            || !res.artists.is_empty()
            || !res.playlists.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &res, Some(7200));
        }
        Ok(res)
    }

    fn requested_recommendations(&self, req: RequestedRecommendationsRequest) -> MoosyncResult<RequestedRecommendationsResponse> {
        let has_related_songs = !req.related_songs.is_empty();
        let cache_key = if !has_related_songs {
            cache_keys::recommendations()
        } else {
            let fingerprint = history_fingerprint(&req.related_songs);
            cache_keys::recommendations_for_history(&fingerprint)
        };
        if !req.refresh {
            if let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key) {
                return Ok(cached);
            }
        }

        // Only query Moosync listening history / analytics when no related_songs were passed.
        let analytics_seeds = if has_related_songs {
            Vec::new()
        } else {
            build_analytics_seeds()
        };
        let seeds: &[Song] = if has_related_songs {
            &req.related_songs
        } else {
            &analytics_seeds
        };

        let songs = if self.is_logged_in() {
            let api_res = {
                let api_client = self.api_client.lock().unwrap();
                api_client
                    .as_ref()
                    .map(|c| block_on(c.get_recommendations_for_songs(seeds)))
            };
            match api_res {
                Some(Ok(songs)) if !songs.is_empty() => songs,
                Some(Ok(empty_songs)) => block_on(
                    self.spotapi.get_recommendations_for_songs(seeds),
                )
                .unwrap_or(empty_songs),
                _ => block_on(self.spotapi.get_recommendations_for_songs(seeds))?,
            }
        } else {
            block_on(self.spotapi.get_recommendations_for_songs(seeds))?
        };
        let res = RequestedRecommendationsResponse { songs };
        if !res.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &res, Some(3600));
        }
        Ok(res)
    }

    fn custom_request(&self, _: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        Err("Not implemented".into())
    }
}

fn build_analytics_seeds() -> Vec<Song> {
    let mut seeds: Vec<Song> = Vec::new();
    let mut seen_song_ids: std::collections::HashSet<String> = std::collections::HashSet::new();

    if let Ok(history) = get_listening_history(GetListeningHistoryRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(25),
            ..Default::default()
        }),
    }) {
        for entry in history.entries {
            if entry.skipped {
                continue;
            }
            if let Some(song) = entry.song
                && seen_song_ids.insert(entry.song_id)
            {
                seeds.push(song);
            }
        }
    }

    if seeds.len() < 15 {
        if let Ok(analytics) = get_analytics(GetAnalyticsRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(15),
                ..Default::default()
            }),
        }) {
            for item in analytics.songs {
                if seeds.len() >= 15 {
                    break;
                }
                if item.play_count > item.skip_count
                    && let Some(song) = item.song
                    && seen_song_ids.insert(item.song_id)
                {
                    seeds.push(song);
                }
            }
        }
    }

    if seeds.len() < 5 {
        if let Ok(top_artists) = get_top_artists(GetTopArtistsRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(5),
                ..Default::default()
            }),
        }) {
            for artist in top_artists.artists {
                if artist.artist_name.trim().is_empty() && artist.artist_id.trim().is_empty() {
                    continue;
                }
                seeds.push(Song {
                    song: Some(InnerSong {
                        title: Some(artist.artist_name.clone()),
                        ..Default::default()
                    }),
                    artists: vec![Artist {
                        artist_id: (!artist.artist_id.is_empty()).then_some(artist.artist_id),
                        artist_name: (!artist.artist_name.is_empty())
                            .then_some(artist.artist_name),
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }
        }
    }

    seeds
}

fn history_fingerprint(related_songs: &[Song]) -> String {
    recommendations_helper::history_fingerprint_from_pieces(related_songs.iter().map(|song| {
        song.song
            .as_ref()
            .and_then(|s| s.id.as_deref().or(s.title.as_deref()))
            .unwrap_or("")
    }))
}

fn is_pref_key(key: &str, name: &str) -> bool {
    key == name
        || key
            .strip_suffix(name)
            .is_some_and(|prefix| prefix.ends_with(':'))
}

impl DatabaseEvents for SpotifyExtension {}
impl PreferenceEvents for SpotifyExtension {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        if let Some(pref) = req.preference {
            if is_pref_key(&pref.key, "soloist_ws_port") {
                let port = self.get_soloist_port();
                self.soloist_player.set_port(port);
                self.ensure_soloist_pairing();
                self.update_soloist_status();
            } else if is_pref_key(&pref.key, "soloist_api_key") {
                self.ensure_soloist_pairing();
                self.update_soloist_status();
            } else if is_pref_key(&pref.key, "client_id")
                || is_pref_key(&pref.key, "client_secret")
            {
                self.refresh_api_client();
            }
        }
        Ok(())
    }
}
impl Extension for SpotifyExtension {}
impl ContextMenu for SpotifyExtension {}

impl SpotifyExtension {
    fn sync_account(&self) {
        let mut api_client = self.api_client.lock().unwrap();
        let mut username = None;
        let mut logged_in = false;
        if let Some(api_client) = api_client.as_mut() {
            if api_client.get_tokens().is_some() {
                if let Ok(name) = block_on(api_client.get_username()) {
                    username = name;
                    logged_in = true;
                }
            }
        }

        let _ = set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "spotify".into(),
                package_name: "app.moosync.spotify".into(),
                name: "Spotify".into(),
                bg_color: "#07C330".into(),
                logged_in,
                icon: "".into(),
                username,
            }),
        });
    }
}

impl Accounts for SpotifyExtension {
    fn perform_account_login(&self, args: PerformAccountLoginRequest) -> MoosyncResult<PerformAccountLoginResponse> {
        if self.api_client.lock().unwrap().is_none() {
            self.refresh_api_client();
        }
        let mut guard = self.api_client.lock().unwrap();
        if let Some(api_client) = guard.as_mut() {
            if args.login_status {
                let url = api_client.login()?;
                return Ok(PerformAccountLoginResponse {
                    url,
                    device_code: None,
                    extra_content: None,
                });
            } else {
                api_client.logout();
                drop(guard);
                if let Err(e) = set_secure(SetSecureRequest {
                    data: Some(PreferenceData {
                        key: "tokens".into(),
                        value: None,
                        ..Default::default()
                    }),
                }) {
                    error!("Failed to clear tokens from secure storage: {}", e);
                }
                self.sync_account();
                self.ensure_soloist_pairing();
                self.update_soloist_status();
                return Ok(PerformAccountLoginResponse {
                    url: "".into(),
                    device_code: None,
                    extra_content: None,
                });
            }
        }
        if args.login_status {
            return Ok(PerformAccountLoginResponse {
                url: String::new(),
                device_code: None,
                extra_content: Some(MISSING_CREDENTIALS_INSTRUCTIONS.to_string()),
            });
        }
        Ok(PerformAccountLoginResponse {
            url: String::new(),
            device_code: None,
            extra_content: None,
        })
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        let mut guard = self.api_client.lock().unwrap();
        if let Some(api_client) = guard.as_mut() {
            block_on(api_client.authorize(req.callback_uri))?;

            let tokens = api_client.get_tokens();
            if let Err(e) = set_secure(SetSecureRequest {
                data: Some(PreferenceData {
                    key: "tokens".into(),
                    value: tokens.map(|t| serde_to_google_value(serde_json::to_value(t).unwrap())),
                    ..Default::default()
                }),
            }) {
                error!("Failed to set tokens in secure storage: {}", e);
            };
            drop(guard);
            self.sync_account();
            let pairing_outcome = self.ensure_soloist_pairing();
            self.update_soloist_status();

            let extra_content = pairing_extra_content(&pairing_outcome);

            return Ok(OauthCallbackResponse { extra_content });
        }
        Err("Missing client credentials".into())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing spotify extension");

    let extension = SpotifyExtension::new();
    let status_item = extension.soloist_player.status_preference_item();

    register_extension(Box::new(extension)).unwrap();
    register_prefs(status_item).unwrap();
    let _ = register_oauth(RegisterOauthRequest {
        url: "spotifyoauthcallback".into(),
    });

    info!("Initialized spotify extension");
}

fn main() {}
