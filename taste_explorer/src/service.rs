//! Turns the listening data sent by the app into recommendations.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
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
        profiles::{ListeningEvent, PlaybackOrigin, TasteProfileStore},
        ranker::{CandidateSource, CandidateTrack, rank_and_select},
    },
    online::OnlineDiscoveryClient,
    playlists,
    runtime::{Clock, HttpQueue},
    songs::{metadata_to_song, parse_seed_songs, song_to_metadata},
};

const COLD_START_HISTORY_THRESHOLD: usize = 3;
const RECOMMENDATIONS_CACHE_TTL_SECS: i64 = 5 * 60;
const EXPLORE_CACHE_KEY: &str = "explore::default";

/// Recommendation settings exactly as the user saved them in the app. A
/// missing setting means its default.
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

/// The user's listening data, read from the app's database for one request.
#[derive(Debug, Clone, Default)]
pub struct Library {
    history: Vec<ListeningEvent>,
    favorites: Vec<TrackMetadata>,
    playlist_songs: Vec<TrackMetadata>,
    songs: Vec<TrackMetadata>,
    session: Vec<TrackMetadata>,
}

impl Library {
    pub fn new(
        history: Vec<ListeningHistoryEntry>,
        favorites: &[Song],
        playlist_songs: &[Song],
        songs: &[Song],
        session: &[Song],
    ) -> Self {
        let to_tracks = |songs: &[Song]| songs.iter().map(song_to_metadata).collect();
        Self {
            history: history.into_iter().filter_map(history_event).collect(),
            favorites: to_tracks(favorites),
            playlist_songs: to_tracks(playlist_songs),
            songs: to_tracks(songs),
            session: to_tracks(session),
        }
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
}

#[derive(Debug, Clone)]
pub enum Operation {
    /// Lists the Taste Mixes that fit the current time of the week.
    ListMixes,
    MixSongs { playlist_id: String },
    Explore,
    Autoplay { queue: Vec<Song> },
    SmartPlaylist(SmartPlaylistInput),
    /// Fills in missing covers and genres of the given songs.
    Enrich { songs: Vec<Song> },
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
    /// Counts the app's cache invalidations. Results are only reused while the
    /// app still reports the epoch they were generated for.
    epoch: Cell<u64>,
    cache: RefCell<HashMap<String, (i64, Vec<Song>)>>,
}

impl RecommendationService {
    pub fn new(http: HttpQueue, clock: Clock) -> Self {
        Self {
            online: OnlineDiscoveryClient::new(http, clock.clone()),
            clock,
            epoch: Cell::new(0),
            cache: RefCell::new(HashMap::new()),
        }
    }

    /// Drops cached songs if the app invalidated them since the last request.
    pub fn sync_epoch(&self, epoch: u64) {
        if epoch > self.epoch.get() {
            self.epoch.set(epoch);
            self.cache.borrow_mut().clear();
        }
    }

    /// Answers `operation` without the user's library if that is possible.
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
                self.read_cached_songs(&mix_cache_key(playlist_id))
                    .map(Output::songs)
            }
            Operation::Explore => self.read_cached_songs(EXPLORE_CACHE_KEY).map(Output::songs),
            Operation::Autoplay { .. } | Operation::SmartPlaylist(_) | Operation::Enrich { .. } => {
                None
            }
        }
    }

    /// `epoch` is the epoch reported by the request that supplied `library`.
    pub async fn run(
        &self,
        operation: Operation,
        settings: Settings,
        library: Library,
        epoch: u64,
    ) -> Output {
        let config = settings.to_config();
        match operation {
            Operation::ListMixes => Output {
                songs: Vec::new(),
                playlists: playlists::build_playlist_list(&config, self.clock.now()),
            },
            Operation::MixSongs { playlist_id } => {
                let Some(blend_override) = playlists::resolve_blend_override(&playlist_id) else {
                    return Output::default();
                };
                let key = mix_cache_key(&playlist_id);
                self.generate_cached(key, epoch, &config, &library, Some(blend_override))
                    .await
            }
            Operation::Explore => {
                self.generate_cached(EXPLORE_CACHE_KEY.to_string(), epoch, &config, &library, None)
                    .await
            }
            Operation::Autoplay { queue } => {
                Output::songs(self.queue_autoplay(&config, &library, &queue).await)
            }
            Operation::SmartPlaylist(input) => self.smart_playlist(&config, &library, input).await,
            Operation::Enrich { mut songs } => {
                self.online.enrich_songs_metadata(&mut songs).await;
                Output::songs(songs)
            }
        }
    }

    async fn generate_cached(
        &self,
        key: String,
        epoch: u64,
        config: &TasteConfig,
        library: &Library,
        blend_override: Option<BlendOverride>,
    ) -> Output {
        let songs = self.generate(config, library, blend_override, &[]).await;
        if !songs.is_empty() && self.epoch.get() == epoch {
            self.cache
                .borrow_mut()
                .insert(key, (self.clock.now(), songs.clone()));
        }
        Output::songs(songs)
    }

    fn read_cached_songs(&self, key: &str) -> Option<Vec<Song>> {
        let cache = self.cache.borrow();
        let (stored_at, songs) = cache.get(key)?;
        self.clock
            .is_fresh(*stored_at, RECOMMENDATIONS_CACHE_TTL_SECS)
            .then(|| songs.clone())
    }

    /// Continues the queue: one song starts a song radio, several songs are
    /// blended with the newest first.
    async fn queue_autoplay(
        &self,
        config: &TasteConfig,
        library: &Library,
        queue: &[Song],
    ) -> Vec<Song> {
        if queue.is_empty() {
            return self.generate(config, library, None, &[]).await;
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
        self.generate(config, library, Some(override_cfg), queue)
            .await
    }

    async fn smart_playlist(
        &self,
        config: &TasteConfig,
        library: &Library,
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
        let library_tracks = &library.songs;
        let mut seed_tracks = Vec::new();
        let mut seen_seed_ids = HashSet::new();
        for seed_id in &input.seed_song_ids {
            if let Some(matched) = library_tracks.iter().find(|track| track.id == *seed_id)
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

        let mut songs = self
            .generate(config, library, Some(override_cfg), &[])
            .await;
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

    async fn generate(
        &self,
        config: &TasteConfig,
        library: &Library,
        explicit_override: Option<BlendOverride>,
        excluded_songs: &[Song],
    ) -> Vec<Song> {
        let now_secs = self.clock.now();
        let mut listening_history = library.history.clone();
        let mut seen_positive_ids = HashSet::new();
        for favorite_track in library.favorites.iter().cloned() {
            seen_positive_ids.insert(favorite_track.id.clone());
            listening_history.push(ListeningEvent {
                track: favorite_track,
                started_at_secs: now_secs,
                listened_secs: 200.0,
                completed: true,
                skipped: false,
                replayed: false,
                origin: PlaybackOrigin::Manual,
            });
        }
        for playlist_track in library.playlist_songs.iter().cloned() {
            if !seen_positive_ids.insert(playlist_track.id.clone()) {
                continue;
            }
            listening_history.push(ListeningEvent {
                track: playlist_track,
                started_at_secs: now_secs,
                listened_secs: 180.0,
                completed: true,
                skipped: false,
                replayed: false,
                origin: PlaybackOrigin::Manual,
            });
        }
        let library_tracks = library.songs.clone();

        let store = TasteProfileStore::build_from_history(
            &listening_history,
            &library_tracks,
            config,
            now_secs,
        );

        let mut merged_override = explicit_override.unwrap_or_default();
        if merged_override.seed_tracks.is_empty() {
            merged_override.seed_tracks = library.session.clone();
        }
        if merged_override.seed_dominance.is_some() && !merged_override.seed_tracks.is_empty() {
            self.hydrate_seed_tracks(&mut merged_override.seed_tracks, &library_tracks)
                .await;
        }

        if listening_history.len() < COLD_START_HISTORY_THRESHOLD {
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

        let blended =
            ProfileBlender::blend_and_cluster(&store, config, now_secs, Some(merged_override));

        let mut candidates = self.online.fetch_online_candidates(&blended, config).await;
        for track in library_tracks {
            candidates.push(CandidateTrack {
                metadata: track,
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
            &store,
            config.engine_mode,
            config.playlist_size,
        );

        let songs: Vec<Song> = ranked
            .into_iter()
            .map(|item| metadata_to_song(&item.metadata))
            .collect();
        if excluded_songs.is_empty() {
            songs
        } else {
            filter_out_songs(songs, excluded_songs)
        }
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

fn mix_cache_key(playlist_id: &str) -> String {
    format!("mix::{playlist_id}")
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
            .map(|value| value.trim().to_ascii_lowercase())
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
            let title = candidate.metadata.title.trim().to_ascii_lowercase();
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
            .map(|value| value.trim().to_ascii_lowercase())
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
                .map(|value| value.trim().to_ascii_lowercase())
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
