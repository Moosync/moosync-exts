//! WASM entry point of the Taste Explorer extension.
//!
//! Uses standard Moosync provider scopes (`RECOMMENDATIONS`, `PLAYLISTS`,
//! `PLAYLIST_SONGS`, `SMART_PLAYLIST`, `ANALYTICS`, `PLAYER_DATA_EVENTS`,
//! `DATABASE_SONG_EVENTS`, `DATABASE_PLAYLIST_EVENTS`) and self-registers its
//! settings via `register_user_preference`. Every request executes
//! synchronously to completion with zero polling.

#![no_main]

use std::{
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
};

use moosync_edk::{
    api::{
        Accounts, ContextMenu, DatabaseEvents, Extension, MoosyncResult, PlayerEvents,
        PlayerProvider, PreferenceEvents, Provider, dropdown_pref, get_bool_pref,
        get_listening_history, get_playlists, get_preference, get_song, get_trimmed_pref,
        host_get_cache, host_set_cache, register_extension, register_user_preference,
        text_input_pref, toggle_pref, unix_timestamp,
    },
    http::{HttpRequest, batch_request_settled},
    types::{
        AnalyticsQueryOptions, GetCacheRequest, GetListeningHistoryRequest, GetPlaylistsRequest,
        GetSongOptions, GetSongRequest, Playlist, PlaylistAddedRequest, PlaylistRemovedRequest,
        PreferenceChangedRequest, PreferenceItem, PreferenceType, PreferenceValue,
        RecommendationContext, RegisterUserPreferenceRequest, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedRecommendationsRequest, RequestedRecommendationsResponse,
        RequestedSmartPlaylistRequest, RequestedSmartPlaylistResponse, SearchableSong,
        SetCacheRequest, Song, SongAddedRequest, SongChangedRequest, SongRemovedRequest,
        preference_value,
    },
    warn,
};
use taste_explorer_core::{
    engine::features::TrackMetadata,
    runtime::{Clock, HttpQueue, run_to_completion},
    service::{
        Library, Operation, Output, RecommendationService, Settings, SmartPlaylistInput,
        filter_excluded_songs,
    },
    songs::song_to_metadata,
    taste::{LibraryState, Storage},
};

const PREF_ENGINE_MODE: &str = "engine_mode";
const PREF_EXPLORATION_RATIO: &str = "exploration_ratio";
const PREF_VIBE: &str = "vibe";
const PREF_LANGUAGE_MODE: &str = "language_mode";
const PREF_PREFERRED_LANGUAGES: &str = "preferred_languages";
const PREF_PREFERRED_GENRES: &str = "preferred_genres";
const PREF_ONLINE_DISCOVERY: &str = "online_discovery";

const FAVORITES_PLAYLIST_ID: &str = "favorites_playlist";
const MAX_SESSION_SONGS: usize = 10;
const HISTORY_PAGE_SIZE: u32 = 200;
const MAX_HISTORY_PAGES: usize = 5;
const MAX_PLAYLISTS_TO_SCAN: usize = 50;

const USER_AGENT: &str = "Moosync-Recommendations/1.0 (https://moosync.app)";
const HTTP_TIMEOUT_MS: u64 = 5_000;

/// Storage Moosync keeps on disk for this extension.
struct HostStorage;

impl Storage for HostStorage {
    fn load(&self, key: &str) -> Option<Vec<u8>> {
        let request = GetCacheRequest {
            key: key.to_string(),
        };
        match host_get_cache(request) {
            Ok(response) => response.data,
            Err(error) => {
                warn!("Failed to read '{}': {:?}", key, error);
                None
            }
        }
    }

    fn save(&self, key: &str, data: &[u8], ttl_secs: u64) {
        let request = SetCacheRequest {
            key: key.to_string(),
            data: data.to_vec(),
            ttl_seconds: Some(ttl_secs),
        };
        match host_set_cache(request) {
            Ok(response) if response.success => {}
            other => warn!("Failed to save '{}': {:?}", key, other),
        }
    }
}

struct TasteExplorer {
    clock: Clock,
    http: HttpQueue,
    service: RecommendationService,
    session_songs: RefCell<VecDeque<TrackMetadata>>,
    library_dirty: Cell<bool>,
    last_state: Cell<Option<LibraryState>>,
}

impl TasteExplorer {
    fn new() -> Self {
        let clock = Clock::default();
        let http = HttpQueue::default();
        Self {
            service: RecommendationService::new(
                http.clone(),
                clock.clone(),
                Box::new(HostStorage),
            ),
            clock,
            http,
            session_songs: RefCell::new(VecDeque::new()),
            library_dirty: Cell::new(true),
            last_state: Cell::new(None),
        }
    }

    fn refresh_clock(&self) {
        match unix_timestamp() {
            Ok(now) => self.clock.set(now as i64),
            Err(error) => warn!("Failed to query host system time: {:?}", error),
        }
    }

    fn load_settings(&self) -> Settings {
        Settings {
            engine_mode: get_trimmed_pref(PREF_ENGINE_MODE),
            exploration_percent: get_preference::<f64>(PREF_EXPLORATION_RATIO).ok().flatten(),
            vibe: get_trimmed_pref(PREF_VIBE),
            language_mode: get_trimmed_pref(PREF_LANGUAGE_MODE),
            preferred_languages: get_trimmed_pref(PREF_PREFERRED_LANGUAGES),
            preferred_genres: get_trimmed_pref(PREF_PREFERRED_GENRES),
            online_discovery: Some(get_bool_pref(PREF_ONLINE_DISCOVERY, true)),
            timezone_offset_minutes: 0,
        }
    }

    fn ensure_taste_current(&self, settings: &Settings) {
        if !self.library_dirty.get()
            && let Some(state) = self.last_state.get()
            && !self.service.needs_library(settings, state)
        {
            return;
        }

        let (library, state) = load_host_library();
        if self.service.needs_library(settings, state) {
            self.service.learn(settings, library, state);
        }
        self.last_state.set(Some(state));
        self.library_dirty.set(false);
    }

    fn execute(&self, operation: Operation, bypass_cache: bool) -> Output {
        self.refresh_clock();
        let settings = self.load_settings();
        if !bypass_cache
            && let Some(cached) = self.service.answer_from_cache(&operation, &settings)
        {
            return cached;
        }

        let uses_taste = !matches!(operation, Operation::ListMixes | Operation::Enrich { .. });
        if uses_taste {
            self.ensure_taste_current(&settings);
        }

        let session: Vec<TrackMetadata> = self.session_songs.borrow().iter().cloned().collect();
        run_to_completion(
            &self.http,
            self.service.run(operation, settings, session),
            send_requests,
        )
    }

    fn invalidate(&self) {
        self.library_dirty.set(true);
        self.service.invalidate_cache();
    }
}

fn load_host_library() -> (Library, LibraryState) {
    let mut history = Vec::new();
    let mut total_plays = 0u64;
    let mut page_token: Option<String> = None;
    let mut seen_tokens = HashSet::new();

    for _ in 0..MAX_HISTORY_PAGES {
        let request = GetListeningHistoryRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(HISTORY_PAGE_SIZE),
                page_token: page_token.clone(),
                ..Default::default()
            }),
        };
        match get_listening_history(request) {
            Ok(response) => {
                total_plays = total_plays.max(response.total_count);
                history.extend(response.entries);
                let next = response
                    .next_page_token
                    .map(|token| token.trim().to_string())
                    .filter(|token| !token.is_empty());
                match next {
                    Some(token) if seen_tokens.insert(token.clone()) => page_token = Some(token),
                    _ => break,
                }
            }
            Err(error) => {
                warn!("Failed to read listening history: {:?}", error);
                break;
            }
        }
    }
    total_plays = total_plays.max(history.len() as u64);

    let library_songs = match get_song(GetSongRequest {
        options: Some(GetSongOptions {
            song: Some(SearchableSong {
                show_in_library: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        }),
    }) {
        Ok(response) => response.songs,
        Err(error) => {
            warn!("Failed to read library songs: {:?}", error);
            Vec::new()
        }
    };

    let playlists = match get_playlists(GetPlaylistsRequest {
        options: Some(Playlist::default()),
        inclusive: Some(false),
    }) {
        Ok(response) => response.playlists,
        Err(error) => {
            warn!("Failed to read playlists: {:?}", error);
            Vec::new()
        }
    };

    let mut favorites = Vec::new();
    let mut playlist_songs = Vec::new();
    for playlist in playlists
        .into_iter()
        .filter(|playlist| playlist.smart_playlist_config.is_none())
        .take(MAX_PLAYLISTS_TO_SCAN)
    {
        let is_favorites = playlist.playlist_id.as_deref() == Some(FAVORITES_PLAYLIST_ID);
        let request = GetSongRequest {
            options: Some(GetSongOptions {
                playlist: Some(playlist),
                ..Default::default()
            }),
        };
        match get_song(request) {
            Ok(response) => {
                if is_favorites {
                    favorites.extend(response.songs);
                } else {
                    playlist_songs.extend(response.songs);
                }
            }
            Err(error) => warn!("Failed to read songs for playlist: {:?}", error),
        }
    }

    let state = LibraryState {
        plays: total_plays,
        songs: library_songs.len() as u64,
        playlist_songs: (favorites.len() + playlist_songs.len()) as u64,
    };
    let library = Library::new(history, &favorites, &playlist_songs, &library_songs);
    (library, state)
}

fn number_input_pref(
    id: &str,
    title: &str,
    subtitle: &str,
    default: f32,
    validation: &str,
) -> PreferenceItem {
    let val = PreferenceValue {
        value: Some(preference_value::Value::NumberValue(default)),
    };
    PreferenceItem {
        pref_type: PreferenceType::NumberInputGroup as i32,
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        validation: validation.into(),
        default: Some(val.clone()),
        value: Some(val),
        ..Default::default()
    }
}

fn register_preferences() {
    let prefs = vec![
        dropdown_pref(
            PREF_ENGINE_MODE,
            "Recommendation Engine Mode",
            "Option 1 uses Audio + Acoustic ML; Option 3 uses lightweight Metadata-Lite clustering",
            "audio_ml",
            &[
                ("audio_ml", "Option 1 · Audio + Acoustic ML"),
                ("metadata_lite", "Option 3 · Metadata-Lite (Fast)"),
            ],
        ),
        number_input_pref(
            PREF_EXPLORATION_RATIO,
            "Exploration Ratio (%)",
            "Percentage of new/unheard tracks blended into recommendations (0 to 100)",
            45.0,
            ">= 0 && <= 100",
        ),
        dropdown_pref(
            PREF_VIBE,
            "Recommendation Vibe",
            "Default energy profile used when generating Taste Mixes and autoplay",
            "auto",
            &[
                ("auto", "Auto (Match Time of Day)"),
                ("upbeat", "Upbeat"),
                ("balanced", "Balanced"),
                ("lowkey", "Lowkey"),
                ("focus", "Focus"),
            ],
        ),
        dropdown_pref(
            PREF_LANGUAGE_MODE,
            "Recommendation Language Mode",
            "Choose whether mixes match your dominant language or blend multiple languages",
            "auto",
            &[
                ("auto", "Auto"),
                ("single_language", "Dominant Language"),
                ("language_mix", "Mix Languages"),
            ],
        ),
        text_input_pref(
            PREF_PREFERRED_LANGUAGES,
            "Preferred Languages",
            "Comma-separated language codes (e.g. en, hi, pa, es)",
            Some(""),
        ),
        text_input_pref(
            PREF_PREFERRED_GENRES,
            "Preferred Genres",
            "Comma-separated genres used for cold-start recommendations",
            Some(""),
        ),
        toggle_pref(
            PREF_ONLINE_DISCOVERY,
            "Online Discovery (ListenBrainz / AcousticBrainz)",
            "Fetch open-source similar tracks and audio features on the fly",
            true,
        ),
    ];

    if let Err(error) = register_user_preference(RegisterUserPreferenceRequest { prefs }) {
        warn!("Failed to register Taste Explorer preferences: {:?}", error);
    }
}

/// Sends all requests in parallel. Failed requests and error statuses become
/// `None`, so discovery continues with whatever is available.
fn send_requests(urls: &[String]) -> Vec<Option<Vec<u8>>> {
    let requests: Vec<HttpRequest> = urls
        .iter()
        .map(|url| {
            HttpRequest::get(url.as_str())
                .header("User-Agent", USER_AGENT)
                .timeout_ms(HTTP_TIMEOUT_MS)
        })
        .collect();
    match batch_request_settled(&requests) {
        Ok(results) => results
            .into_iter()
            .map(|result| result.ok().filter(|resp| resp.is_success()))
            .map(|resp| resp.map(|resp| resp.body))
            .collect(),
        Err(error) => {
            warn!("Discovery requests failed: {:?}", error);
            Vec::new()
        }
    }
}

impl Extension for TasteExplorer {}
impl Accounts for TasteExplorer {}
impl ContextMenu for TasteExplorer {}
impl PlayerProvider for TasteExplorer {}

impl PlayerEvents for TasteExplorer {
    fn song_changed(&self, req: SongChangedRequest) -> MoosyncResult<()> {
        if let Some(song) = req.song {
            let track = song_to_metadata(&song);
            let mut session = self.session_songs.borrow_mut();
            session.retain(|existing| existing.id != track.id);
            session.push_front(track);
            while session.len() > MAX_SESSION_SONGS {
                session.pop_back();
            }
            self.library_dirty.set(true);
        }
        Ok(())
    }
}

impl DatabaseEvents for TasteExplorer {
    fn song_added(&self, _req: SongAddedRequest) -> MoosyncResult<()> {
        self.invalidate();
        Ok(())
    }

    fn song_removed(&self, _req: SongRemovedRequest) -> MoosyncResult<()> {
        self.invalidate();
        Ok(())
    }

    fn playlist_added(&self, _req: PlaylistAddedRequest) -> MoosyncResult<()> {
        self.invalidate();
        Ok(())
    }

    fn playlist_removed(&self, _req: PlaylistRemovedRequest) -> MoosyncResult<()> {
        self.invalidate();
        Ok(())
    }
}

impl PreferenceEvents for TasteExplorer {
    fn preference_changed(&self, _req: PreferenceChangedRequest) -> MoosyncResult<()> {
        self.invalidate();
        Ok(())
    }
}

impl Provider for TasteExplorer {
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let context = req.context();
        let is_autoplay = context == RecommendationContext::Autoplay
            || (!req.related_songs.is_empty() && context != RecommendationContext::Explore);
        if req.refresh && !is_autoplay {
            self.service.invalidate_explore_cache();
        }
        let operation = if is_autoplay {
            Operation::Autoplay {
                queue: req.related_songs,
            }
        } else {
            Operation::Explore
        };
        let output = self.execute(operation, req.refresh && !is_autoplay);
        let songs = filter_excluded_songs(
            output.songs,
            &req.exclude_song_ids,
            &req.exclude_titles_artists,
            req.limit,
        );
        Ok(RequestedRecommendationsResponse { songs })
    }

    fn requested_playlists(
        &self,
        _req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let output = self.execute(Operation::ListMixes, false);
        Ok(RequestedPlaylistsResponse {
            playlists: output.playlists,
        })
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let output = self.execute(
            Operation::MixSongs {
                playlist_id: req.id,
            },
            req.refresh,
        );
        Ok(RequestedPlaylistSongsResponse {
            songs: output.songs,
            next_page_token: None,
        })
    }

    fn requested_smart_playlist(
        &self,
        req: RequestedSmartPlaylistRequest,
    ) -> MoosyncResult<RequestedSmartPlaylistResponse> {
        let config = req.config.unwrap_or_default();
        let input = SmartPlaylistInput {
            name: req.name.unwrap_or_default(),
            mood: config.mood.unwrap_or_default(),
            languages: config.languages.join(", "),
            genres: config.genres.join(", "),
            seed_songs: String::new(),
            seed_song_ids: config.seed_song_ids,
            hydrated_seed_songs: req.seed_songs,
        };
        let output = self.execute(Operation::SmartPlaylist(input), true);
        Ok(RequestedSmartPlaylistResponse {
            playlist: output.playlists.into_iter().next(),
            songs: output.songs,
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    register_preferences();
    if let Err(error) = register_extension(Box::new(TasteExplorer::new())) {
        warn!("Failed to register Taste Explorer: {:?}", error);
    }
}
