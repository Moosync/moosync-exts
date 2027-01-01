//! Turns the user's listening data into recommendations, Taste Mixes, and
//! dynamic Smart Playlists.

use std::{
    cell::RefCell,
    collections::HashSet,
    rc::Rc,
};

use songs_proto::moosync::types::{ListeningHistoryEntry, PlaybackSource, Playlist, Song};

use crate::{
    engine::{
        clustering::{BlendOverride, ProfileBlender},
        config::{
            TasteConfig, VibePreference, parse_engine_mode, parse_genre_list, parse_language_mode,
            parse_preferred_languages, parse_vibe_preference,
        },
        context::EnergyVibe,
        features::TrackMetadata,
        profiles::{ListeningEvent, PlaybackOrigin},
        ranker::{CandidateSource, CandidateTrack, normalize_title_for_dedup, rank_and_select},
    },
    online::OnlineDiscoveryClient,
    playlists,
    runtime::{Clock, HttpQueue},
    songs::{metadata_to_song, parse_seed_songs, song_to_metadata},
    taste::{LibraryState, MixFactors, Storage, Taste, TasteStore},
};

const COLD_START_HISTORY_THRESHOLD: usize = 3;
const EXPLORE_CACHE_TTL_SECS: i64 = 5 * 60;

/// Recommendation settings as configured by the user. A missing setting falls
/// back to its default.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub engine_mode: Option<String>,
    pub exploration_percent: Option<f64>,
    pub vibe: Option<String>,
    pub language_mode: Option<String>,
    pub preferred_languages: Option<String>,
    pub preferred_genres: Option<String>,
    pub online_discovery: Option<bool>,
    pub timezone_offset_minutes: i32,
}

impl Settings {
    pub fn to_config(&self) -> TasteConfig {
        TasteConfig {
            engine_mode: parse_engine_mode(self.engine_mode.as_deref() == Some("metadata_lite")),
            exploration_ratio: self
                .exploration_percent
                .map(|percent| (percent as f32 / 100.0).clamp(0.0, 1.0))
                .unwrap_or(0.45),
            vibe_preference: self
                .vibe
                .as_deref()
                .map(parse_vibe_preference)
                .unwrap_or(VibePreference::Auto),
            language_mode: parse_language_mode(self.language_mode.as_deref().unwrap_or("auto")),
            preferred_languages: self
                .preferred_languages
                .as_deref()
                .map(parse_preferred_languages)
                .unwrap_or_default(),
            preferred_genres: self
                .preferred_genres
                .as_deref()
                .map(parse_genre_list)
                .unwrap_or_default(),
            online_discovery: self.online_discovery.unwrap_or(true),
            timezone_offset_minutes: self.timezone_offset_minutes,
            ..TasteConfig::default()
        }
    }
}

/// The user's listening data, read from the host database.
#[derive(Debug, Clone, Default)]
pub struct Library {
    history: Vec<ListeningEvent>,
    favorites: Vec<TrackMetadata>,
    playlist_songs: Vec<TrackMetadata>,
    songs: Vec<TrackMetadata>,
}

impl Library {
    pub fn new(
        history: Vec<ListeningHistoryEntry>,
        favorites: &[Song],
        playlist_songs: &[Song],
        songs: &[Song],
    ) -> Self {
        let to_tracks = |songs: &[Song]| songs.iter().map(song_to_metadata).collect();
        Self {
            history: history.into_iter().filter_map(history_event).collect(),
            favorites: to_tracks(favorites),
            playlist_songs: to_tracks(playlist_songs),
            songs: to_tracks(songs),
        }
    }

    /// Favorites and saved playlist songs count as finished plays.
    fn listening_events(&self, now_secs: i64) -> Vec<ListeningEvent> {
        let finished = |track: &TrackMetadata, listened_secs| ListeningEvent {
            track: track.clone(),
            started_at_secs: now_secs,
            listened_secs,
            completed: true,
            skipped: false,
            replayed: false,
            origin: PlaybackOrigin::Manual,
        };
        let mut events = self.history.clone();
        let mut seen_ids = HashSet::new();
        for track in &self.favorites {
            seen_ids.insert(track.id.clone());
            events.push(finished(track, 200.0));
        }
        for track in &self.playlist_songs {
            if seen_ids.insert(track.id.clone()) {
                events.push(finished(track, 180.0));
            }
        }
        events
    }
}

#[derive(Debug, Clone, Default)]
pub struct SmartPlaylistInput {
    pub name: String,
    pub mood: String,
    pub languages: String,
    pub genres: String,
    pub seed_songs: String,
    pub seed_song_ids: Vec<String>,
    pub hydrated_seed_songs: Vec<Song>,
}

#[derive(Debug, Clone)]
pub enum Operation {
    /// Lists the Taste Mixes that fit the current time of the week.
    ListMixes,
    MixSongs {
        playlist_id: String,
    },
    Explore,
    Autoplay {
        queue: Vec<Song>,
    },
    SmartPlaylist(SmartPlaylistInput),
    /// Fills in missing covers and genres of the given songs.
    Enrich {
        songs: Vec<Song>,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Output {
    pub songs: Vec<Song>,
    pub playlists: Vec<Playlist>,
}

impl Output {
    fn songs(songs: Vec<Song>) -> Self {
        Self {
            songs,
            playlists: Vec::new(),
        }
    }
}

pub struct RecommendationService {
    clock: Clock,
    online: OnlineDiscoveryClient,
    store: TasteStore,
    taste: RefCell<Option<Rc<Taste>>>,
    explore: RefCell<Option<(i64, Vec<Song>)>>,
}

impl RecommendationService {
    pub fn new(http: HttpQueue, clock: Clock, storage: Box<dyn Storage>) -> Self {
        Self {
            online: OnlineDiscoveryClient::new(http, clock.clone()),
            store: TasteStore::new(storage, clock.clone()),
            clock,
            taste: RefCell::new(None),
            explore: RefCell::new(None),
        }
    }

    /// Clears in-memory Explore and taste caches after preference or library
    /// changes.
    pub fn invalidate_cache(&self) {
        *self.explore.borrow_mut() = None;
        *self.taste.borrow_mut() = None;
    }

    /// Clears the short-lived Explore cache (e.g. on explicit refresh).
    pub fn invalidate_explore_cache(&self) {
        *self.explore.borrow_mut() = None;
    }

    /// Whether the profiles are missing or outdated, so that `learn` has to be
    /// called before `run`.
    pub fn needs_library(&self, settings: &Settings, state: LibraryState) -> bool {
        let config = settings.to_config();
        let mut taste = self.taste.borrow_mut();
        if taste.is_none() {
            *taste = self.store.load_taste();
        }
        !taste
            .as_ref()
            .is_some_and(|taste| self.store.is_current(taste, &config, state))
    }

    /// Builds the taste profiles from the user's library and saves them.
    pub fn learn(&self, settings: &Settings, library: Library, state: LibraryState) {
        let now_secs = self.clock.now();
        let events = library.listening_events(now_secs);
        let config = settings.to_config();
        let taste = Taste::learn(&events, library.songs, state, &config, now_secs);
        self.store.save_taste(&taste);
        *self.taste.borrow_mut() = Some(Rc::new(taste));
    }

    /// Answers `operation` without generating songs if that is possible.
    pub fn answer_from_cache(&self, operation: &Operation, settings: &Settings) -> Option<Output> {
        match operation {
            Operation::ListMixes => Some(Output {
                songs: Vec::new(),
                playlists: playlists::build_playlist_list(&settings.to_config(), self.clock.now()),
            }),
            Operation::MixSongs { playlist_id } => {
                if playlists::resolve_blend_override(playlist_id).is_none() {
                    return Some(Output::default());
                }
                let factors = MixFactors::new(&settings.to_config(), self.clock.now());
                let tracks = self.store.load_mix(playlist_id, &factors)?;
                Some(Output::songs(to_songs(&tracks)))
            }
            Operation::Explore => self.cached_explore_songs().map(Output::songs),
            Operation::Autoplay { .. } | Operation::SmartPlaylist(_) | Operation::Enrich { .. } => {
                None
            }
        }
    }

    /// Executes `operation` using the learned taste profile and recent
    /// `session` tracks.
    pub async fn run(
        &self,
        operation: Operation,
        settings: Settings,
        session: Vec<TrackMetadata>,
    ) -> Output {
        let config = settings.to_config();
        let taste = self.taste.borrow().clone().unwrap_or_default();
        match operation {
            Operation::ListMixes => Output {
                songs: Vec::new(),
                playlists: playlists::build_playlist_list(&config, self.clock.now()),
            },
            Operation::MixSongs { playlist_id } => {
                Output::songs(self.mix_songs(&config, &taste, session, &playlist_id).await)
            }
            Operation::Explore => {
                let songs = to_songs(&self.generate(&config, &taste, session, None, &[]).await);
                if !songs.is_empty() {
                    *self.explore.borrow_mut() = Some((self.clock.now(), songs.clone()));
                }
                Output::songs(songs)
            }
            Operation::Autoplay { queue } => {
                Output::songs(self.queue_autoplay(&config, &taste, session, &queue).await)
            }
            Operation::SmartPlaylist(input) => {
                self.smart_playlist(&config, &taste, session, input).await
            }
            Operation::Enrich { mut songs } => {
                self.online.enrich_songs_metadata(&mut songs).await;
                Output::songs(songs)
            }
        }
    }

    fn cached_explore_songs(&self) -> Option<Vec<Song>> {
        let explore = self.explore.borrow();
        let (stored_at, songs) = explore.as_ref()?;
        self.clock
            .is_fresh(*stored_at, EXPLORE_CACHE_TTL_SECS)
            .then(|| songs.clone())
    }

    /// Generates a Taste Mix and saves it. It then stays the same until its
    /// factors change.
    async fn mix_songs(
        &self,
        config: &TasteConfig,
        taste: &Taste,
        session: Vec<TrackMetadata>,
        playlist_id: &str,
    ) -> Vec<Song> {
        let Some(blend_override) = playlists::resolve_blend_override(playlist_id) else {
            return Vec::new();
        };
        let factors = MixFactors::new(config, self.clock.now());
        let tracks = self
            .generate(config, taste, session, Some(blend_override), &[])
            .await;
        let songs = to_songs(&tracks);
        if !tracks.is_empty() {
            self.store.save_mix(playlist_id, factors, tracks);
        }
        songs
    }

    /// Continues the queue: one song starts a song radio, several songs are
    /// blended with the newest first.
    async fn queue_autoplay(
        &self,
        config: &TasteConfig,
        taste: &Taste,
        session: Vec<TrackMetadata>,
        queue: &[Song],
    ) -> Vec<Song> {
        if queue.is_empty() {
            return to_songs(&self.generate(config, taste, session, None, &[]).await);
        }
        let mut seen_ids = HashSet::new();
        let seed_tracks = queue
            .iter()
            .rev()
            .map(song_to_metadata)
            .filter(|track| seen_ids.insert(track.id.clone()))
            .collect();
        let exploration_ratio = if queue.len() == 1 { 0.55 } else { 0.50 };
        let override_cfg = BlendOverride {
            seed_tracks,
            seed_dominance: Some(0.80),
            exploration_ratio: Some(exploration_ratio),
            ..BlendOverride::default()
        };
        let tracks = self
            .generate(config, taste, session, Some(override_cfg), queue)
            .await;
        filter_out_songs(to_songs(&tracks), queue)
    }

    async fn smart_playlist(
        &self,
        config: &TasteConfig,
        taste: &Taste,
        session: Vec<TrackMetadata>,
        input: SmartPlaylistInput,
    ) -> Output {
        let vibe = match parse_vibe_preference(&input.mood) {
            VibePreference::Upbeat => Some(EnergyVibe::Upbeat),
            VibePreference::Balanced => Some(EnergyVibe::Balanced),
            VibePreference::Lowkey => Some(EnergyVibe::Lowkey),
            VibePreference::Focus => Some(EnergyVibe::Focus),
            VibePreference::Auto => None,
        };
        let languages = parse_preferred_languages(&input.languages);
        let forced_tags = parse_genre_list(&input.genres);
        let library_tracks = &taste.songs;
        let mut seed_tracks = Vec::new();
        let mut seen_seed_ids = HashSet::new();
        for song in &input.hydrated_seed_songs {
            let metadata = song_to_metadata(song);
            if seen_seed_ids.insert(metadata.id.clone()) {
                seed_tracks.push(metadata);
            }
        }
        for seed_id in &input.seed_song_ids {
            if !seen_seed_ids.contains(seed_id)
                && let Some(matched) = library_tracks.iter().find(|track| track.id == *seed_id)
                && seen_seed_ids.insert(matched.id.clone())
            {
                seed_tracks.push(matched.clone());
            }
        }
        if !input.seed_songs.trim().is_empty() {
            for parsed in parse_seed_songs(&input.seed_songs, library_tracks) {
                if seen_seed_ids.insert(parsed.id.clone()) {
                    seed_tracks.push(parsed);
                }
            }
        }

        let raw_name = input.name.trim();
        let playlist_name = if !raw_name.is_empty() {
            raw_name.to_string()
        } else if !forced_tags.is_empty() {
            format!("Smart Mix · {}", forced_tags[0])
        } else if let Some(selected_vibe) = vibe {
            format!("Smart Mix · {}", selected_vibe.label())
        } else if let Some(first_seed) = seed_tracks.first() {
            format!("Smart Mix · {}", first_seed.title)
        } else {
            "Smart Mix".to_string()
        };

        let override_cfg = BlendOverride {
            vibe,
            preferred_languages: (!languages.is_empty()).then_some(languages),
            forced_tags,
            exploration_ratio: Some(0.65),
            seed_tracks,
            ..BlendOverride::default()
        };

        let tracks = self
            .generate(config, taste, session, Some(override_cfg), &[])
            .await;
        let mut songs = to_songs(&tracks);
        if !songs.is_empty() {
            self.online.enrich_songs_metadata(&mut songs).await;
        }
        let cover_path = songs.iter().find_map(|song| {
            song.song.as_ref().and_then(|inner| {
                inner
                    .song_cover_path_high
                    .clone()
                    .or_else(|| inner.song_cover_path_low.clone())
            })
        });

        let playlist = Playlist {
            playlist_name,
            playlist_desc: Some("Created with Moosync Taste Explorer ML.".to_string()),
            playlist_coverpath: cover_path,
            ..Default::default()
        };
        Output {
            songs,
            playlists: vec![playlist],
        }
    }

    /// Returns the best songs first.
    async fn generate(
        &self,
        config: &TasteConfig,
        taste: &Taste,
        session: Vec<TrackMetadata>,
        explicit_override: Option<BlendOverride>,
        excluded_songs: &[Song],
    ) -> Vec<TrackMetadata> {
        let now_secs = self.clock.now();
        let library_tracks = &taste.songs;
        let mut merged_override = explicit_override.unwrap_or_default();
        if merged_override.seed_tracks.is_empty() {
            merged_override.seed_tracks = session;
        }
        if merged_override.seed_dominance.is_some() && !merged_override.seed_tracks.is_empty() {
            self.hydrate_seed_tracks(&mut merged_override.seed_tracks, library_tracks)
                .await;
        }

        if taste.event_count < COLD_START_HISTORY_THRESHOLD {
            if merged_override.forced_tags.is_empty() {
                if !config.preferred_genres.is_empty() {
                    merged_override.forced_tags = config.preferred_genres.clone();
                } else if let Some(vibe) = merged_override.vibe {
                    merged_override.forced_tags = vec![vibe.key().to_string()];
                }
            }
            if merged_override.preferred_languages.is_none()
                && !config.preferred_languages.is_empty()
            {
                merged_override.preferred_languages = Some(config.preferred_languages.clone());
            }
            if merged_override.seed_tracks.is_empty() {
                merged_override.seed_tracks = library_tracks.iter().take(2).cloned().collect();
            }
        }

        let blended = ProfileBlender::blend_and_cluster(
            &taste.profiles,
            config,
            now_secs,
            Some(merged_override),
        );

        let mut candidates = self.online.fetch_online_candidates(&blended, config).await;
        for track in library_tracks {
            candidates.push(CandidateTrack {
                metadata: track.clone(),
                source: CandidateSource::LocalLibrary,
                collaborative_score: 0.45,
            });
        }
        if !excluded_songs.is_empty() {
            candidates = filter_out_candidate_tracks(candidates, excluded_songs);
        }

        let ranked = rank_and_select(
            candidates,
            &blended,
            &taste.profiles,
            config.engine_mode,
            config.playlist_size,
        );

        ranked.into_iter().map(|item| item.metadata).collect()
    }

    async fn hydrate_seed_tracks(
        &self,
        seeds: &mut [TrackMetadata],
        library_tracks: &[TrackMetadata],
    ) {
        let mut missing_indices = Vec::new();
        let mut songs_to_enrich = Vec::new();

        for (index, seed) in seeds.iter_mut().enumerate() {
            if !seed.genres.is_empty() {
                continue;
            }
            let title_key = seed.title.trim().to_ascii_lowercase();
            let artist_key = seed.primary_artist_key();
            if let Some(matched) = library_tracks.iter().find(|track| {
                track.id == seed.id
                    || (!title_key.is_empty()
                        && track.title.trim().to_ascii_lowercase() == title_key
                        && (artist_key.is_empty() || track.primary_artist_key() == artist_key))
            }) {
                if !matched.genres.is_empty() {
                    seed.genres = matched.genres.clone();
                }
                if seed.tags.is_empty() && !matched.tags.is_empty() {
                    seed.tags = matched.tags.clone();
                }
                if seed.language.is_none() {
                    seed.language = matched.language.clone();
                }
                if seed.year.is_none() {
                    seed.year = matched.year;
                }
            }
            if seed.genres.is_empty() {
                missing_indices.push(index);
                songs_to_enrich.push(metadata_to_song(seed));
            }
        }

        if songs_to_enrich.is_empty() {
            return;
        }
        self.online
            .enrich_songs_metadata(&mut songs_to_enrich)
            .await;
        for (index, enriched) in missing_indices.into_iter().zip(songs_to_enrich.into_iter()) {
            let genres: Vec<String> = enriched
                .genre
                .into_iter()
                .filter_map(|genre| genre.genre_name)
                .filter(|name| !name.trim().is_empty())
                .collect();
            if !genres.is_empty() {
                seeds[index].genres = genres;
            }
        }
    }
}

/// Applies explicit host-supplied exclusions and an optional limit to generated
/// recommendation songs.
pub fn filter_excluded_songs(
    songs: Vec<Song>,
    exclude_ids: &[String],
    exclude_titles_artists: &[String],
    limit: Option<u32>,
) -> Vec<Song> {
    let excluded_ids: HashSet<&str> = exclude_ids
        .iter()
        .map(String::as_str)
        .filter(|id| !id.trim().is_empty())
        .collect();
    let excluded_keys: HashSet<String> = exclude_titles_artists
        .iter()
        .map(|entry| entry.trim().to_ascii_lowercase())
        .filter(|entry| !entry.is_empty())
        .collect();

    let mut filtered: Vec<Song> = songs
        .into_iter()
        .filter(|song| {
            if let Some(id) = song
                .song
                .as_ref()
                .and_then(|inner| inner.id.as_deref())
                .filter(|value| !value.trim().is_empty())
                && excluded_ids.contains(id)
            {
                return false;
            }
            if !excluded_keys.is_empty()
                && let Some(raw_title) = song
                    .song
                    .as_ref()
                    .and_then(|inner| inner.title.as_deref())
                    .filter(|value| !value.trim().is_empty())
            {
                let artist = song
                    .artists
                    .first()
                    .and_then(|a| a.artist_name.as_deref())
                    .map(|value| value.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let raw_key = format!("{}::{artist}", raw_title.trim().to_ascii_lowercase());
                let norm_key = format!("{}::{artist}", normalize_title_for_dedup(raw_title));
                if excluded_keys.contains(&raw_key) || excluded_keys.contains(&norm_key) {
                    return false;
                }
            }
            true
        })
        .collect();

    if let Some(max_items) = limit.filter(|count| *count > 0) {
        filtered.truncate(max_items as usize);
    }
    filtered
}

fn to_songs(tracks: &[TrackMetadata]) -> Vec<Song> {
    tracks.iter().map(metadata_to_song).collect()
}

fn history_event(entry: ListeningHistoryEntry) -> Option<ListeningEvent> {
    let origin = match entry.source() {
        PlaybackSource::Autoplay => PlaybackOrigin::Autoplay,
        PlaybackSource::Unknown => PlaybackOrigin::Unknown,
        _ => PlaybackOrigin::Manual,
    };
    let mut track = song_to_metadata(entry.song.as_ref()?);
    if track.duration_secs.is_none() {
        track.duration_secs = entry.song_duration;
    }
    Some(ListeningEvent {
        track,
        started_at_secs: entry.started_at,
        listened_secs: entry.listened_seconds,
        completed: entry.completed,
        skipped: entry.skipped,
        replayed: entry.replayed,
        origin,
    })
}

fn filter_out_candidate_tracks(
    candidates: Vec<CandidateTrack>,
    excluded: &[Song],
) -> Vec<CandidateTrack> {
    let mut excluded_ids = HashSet::new();
    let mut excluded_keys = HashSet::new();
    for song in excluded {
        if let Some(id) = song
            .song
            .as_ref()
            .and_then(|inner| inner.id.as_deref())
            .filter(|value| !value.trim().is_empty())
        {
            excluded_ids.insert(id.to_string());
        }
        if let Some(title) = song
            .song
            .as_ref()
            .and_then(|inner| inner.title.as_deref())
            .map(normalize_title_for_dedup)
            .filter(|value| !value.is_empty())
        {
            let artist = song
                .artists
                .first()
                .and_then(|a| a.artist_name.as_deref())
                .map(|value| value.trim().to_ascii_lowercase())
                .unwrap_or_default();
            excluded_keys.insert(format!("{title}::{artist}"));
        }
    }

    candidates
        .into_iter()
        .filter(|candidate| {
            if !candidate.metadata.id.trim().is_empty()
                && excluded_ids.contains(&candidate.metadata.id)
            {
                return false;
            }
            let title = normalize_title_for_dedup(&candidate.metadata.title);
            let artist = candidate
                .metadata
                .artists
                .first()
                .map(|value| value.trim().to_ascii_lowercase())
                .unwrap_or_default();
            if !title.is_empty() && excluded_keys.contains(&format!("{title}::{artist}")) {
                return false;
            }
            true
        })
        .collect()
}

fn filter_out_songs(candidates: Vec<Song>, excluded: &[Song]) -> Vec<Song> {
    let mut excluded_ids = HashSet::new();
    let mut excluded_keys = HashSet::new();
    for song in excluded {
        if let Some(id) = song
            .song
            .as_ref()
            .and_then(|inner| inner.id.as_deref())
            .filter(|value| !value.trim().is_empty())
        {
            excluded_ids.insert(id.to_string());
        }
        if let Some(title) = song
            .song
            .as_ref()
            .and_then(|inner| inner.title.as_deref())
            .map(normalize_title_for_dedup)
            .filter(|value| !value.is_empty())
        {
            let artist = song
                .artists
                .first()
                .and_then(|a| a.artist_name.as_deref())
                .map(|value| value.trim().to_ascii_lowercase())
                .unwrap_or_default();
            excluded_keys.insert(format!("{title}::{artist}"));
        }
    }

    candidates
        .into_iter()
        .filter(|candidate| {
            if let Some(id) = candidate
                .song
                .as_ref()
                .and_then(|inner| inner.id.as_deref())
                .filter(|value| !value.trim().is_empty())
                && excluded_ids.contains(id)
            {
                return false;
            }
            if let Some(title) = candidate
                .song
                .as_ref()
                .and_then(|inner| inner.title.as_deref())
                .map(normalize_title_for_dedup)
                .filter(|value| !value.is_empty())
            {
                let artist = candidate
                    .artists
                    .first()
                    .and_then(|a| a.artist_name.as_deref())
                    .map(|value| value.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                if excluded_keys.contains(&format!("{title}::{artist}")) {
                    return false;
                }
            }
            true
        })
        .collect()
}
