//! Seed collection, diversity sampling, and deduplication for Subsonic recommendations.

pub mod helper;

use std::collections::HashSet;
use std::ptr;

use moosync_edk::{
    api::{get_analytics, get_listening_history, get_top_artists, get_top_genres},
    types::{
        AnalyticsQueryOptions, AnalyticsSortBy, Artist, GetAnalyticsRequest,
        GetListeningHistoryRequest, GetTopArtistsRequest, GetTopGenresRequest, InnerSong, Song,
        SongAnalytics,
    },
    warn,
};

pub use self::helper::{
    accept_unique_recommendation, format_song_identity_key, normalize_identity_key,
    normalize_subsonic_song_id, resolve_recommendation_limit,
};
use crate::mapper::song_raw_id;
use crate::matching::{PACKAGE_NAME, history_fingerprint_from_pieces};

const MAX_ANALYTICS_SEEDS: usize = 15;
const MAX_RECENT_HISTORY_SEEDS: usize = 5;

/// Request-scoped exclusions and limit for Subsonic recommendations.
pub struct RecommendationOptions<'a> {
    pub exclude_song_ids: &'a [String],
    pub exclude_titles_artists: &'a [String],
    pub limit: usize,
}

/// Deduplicating accumulator pre-seeded with seeds and host exclusions.
pub struct RecommendationCollector {
    results: Vec<Song>,
    seen_ids: HashSet<String>,
    seen_keys: HashSet<String>,
    limit: usize,
}

impl RecommendationCollector {
    /// Creates a collector pre-seeded with `seed_songs` and request exclusions.
    pub fn from_request(seed_songs: &[Song], opts: &RecommendationOptions<'_>) -> Self {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        for song in seed_songs {
            if let Some(raw_id) = song_raw_id(song) {
                seen_ids.insert(raw_id);
            }
            let key = song_identity_key(song);
            if key != "|" {
                seen_keys.insert(key);
            }
        }
        for excluded_id in opts.exclude_song_ids {
            let normalized = normalize_subsonic_song_id(excluded_id);
            if !normalized.is_empty() {
                seen_ids.insert(normalized);
            }
        }
        for excluded_key in opts.exclude_titles_artists {
            if let Some(key) = normalize_identity_key(excluded_key) {
                seen_keys.insert(key);
            }
        }
        Self {
            results: Vec::new(),
            seen_ids,
            seen_keys,
            limit: opts.limit,
        }
    }

    /// Filters a cached recommendation list against current seeds, exclusions, and limit.
    pub fn filter_cached(
        songs: Vec<Song>,
        seed_songs: &[Song],
        opts: &RecommendationOptions<'_>,
    ) -> Vec<Song> {
        let mut collector = Self::from_request(seed_songs, opts);
        collector.extend_unique(songs);
        collector.into_songs()
    }

    /// Returns `true` when the collector has reached its configured item limit.
    pub fn is_full(&self) -> bool {
        self.results.len() >= self.limit
    }

    /// Appends `song` if under limit and not previously seen by ID or `title|artist`.
    pub fn push_unique(&mut self, song: Song) {
        let raw_id = song_raw_id(&song).unwrap_or_default();
        let key = song_identity_key(&song);
        if accept_unique_recommendation(
            &raw_id,
            &key,
            &mut self.seen_ids,
            &mut self.seen_keys,
            self.results.len(),
            self.limit,
        ) {
            self.results.push(song);
        }
    }

    /// Appends all unique songs from `songs` until the collector reaches its limit.
    pub fn extend_unique(&mut self, songs: impl IntoIterator<Item = Song>) {
        for song in songs {
            if self.is_full() {
                break;
            }
            self.push_unique(song);
        }
    }

    /// Consumes the collector and returns the accumulated recommendations.
    pub fn into_songs(self) -> Vec<Song> {
        self.results
    }
}

/// Computes the normalized `title|artist` identity key for `song`.
pub fn song_identity_key(song: &Song) -> String {
    let title = song.song.as_ref().and_then(|s| s.title.as_deref());
    let artist = song.artists.first().and_then(|a| a.artist_name.as_deref());
    format_song_identity_key(title, artist)
}

/// Selects up to `max_seeds` songs while preferring distinct primary artists.
pub fn sample_diverse_seeds<'a>(songs: &'a [Song], max_seeds: usize) -> Vec<&'a Song> {
    let mut seeds = Vec::new();
    let mut seen_artists = HashSet::new();
    let step = (songs.len() / max_seeds.max(1)).max(1);

    for song in songs.iter().step_by(step) {
        if seeds.len() >= max_seeds {
            break;
        }
        let artist_name = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if artist_name.is_empty() || seen_artists.insert(artist_name) {
            seeds.push(song);
        }
    }

    for song in songs {
        if seeds.len() >= max_seeds {
            break;
        }
        if !seeds.iter().any(|existing| ptr::eq(*existing, song)) {
            seeds.push(song);
        }
    }

    seeds
}

/// Returns a stable fingerprint summarizing the ordered list of seed `songs`.
pub fn history_fingerprint(songs: &[Song]) -> String {
    history_fingerprint_from_pieces(songs.iter().map(|song| {
        let inner = song.song.as_ref();
        helper::history_fingerprint_piece(
            inner.and_then(|s| s.id.as_deref()),
            inner.and_then(|s| s.title.as_deref()),
        )
    }))
}

/// Returns a stable deduplication key for an analytics or history seed song.
fn seed_dedup_key(explicit_id: String, song: &Song) -> String {
    if !explicit_id.trim().is_empty() {
        return explicit_id;
    }
    song.song
        .as_ref()
        .and_then(|s| s.id.clone())
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| song_identity_key(song))
}

/// Appends eligible analytics tracks, prioritizing strong positive signals first.
fn append_analytics_items(
    items: Vec<SongAnalytics>,
    seeds: &mut Vec<Song>,
    seen_song_ids: &mut HashSet<String>,
) {
    let (prioritized, regular): (Vec<_>, Vec<_>) = items
        .into_iter()
        .filter(|item| {
            helper::is_eligible_analytics_seed(
                item.play_count,
                item.skip_count,
                item.playlist_add_count,
                item.replay_count,
                item.feedback,
            )
        })
        .partition(|item| {
            helper::has_strong_positive_signal(
                item.playlist_add_count,
                item.replay_count,
                item.feedback,
            )
        });

    for item in prioritized.into_iter().chain(regular) {
        if seeds.len() >= MAX_ANALYTICS_SEEDS {
            break;
        }
        if let Some(song) = item.song {
            let dedup_key = seed_dedup_key(item.song_id, &song);
            if dedup_key != "|" && seen_song_ids.insert(dedup_key) {
                seeds.push(song);
            }
        }
    }
}

/// Queries Moosync analytics with `AFFINITY` sorting, excluding skipped and dismissed tracks.
fn fetch_affinity_analytics(extension: Option<&str>, limit: u32) -> Vec<SongAnalytics> {
    match get_analytics(GetAnalyticsRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(limit),
            sort_by: Some(AnalyticsSortBy::Affinity as i32),
            extension: extension.map(ToOwned::to_owned),
            exclude_skipped: Some(true),
            exclude_dismissed: Some(true),
            ..Default::default()
        }),
    }) {
        Ok(resp) => resp.songs,
        Err(err) => {
            warn!("Subsonic get_analytics failed during recommendation seeding: {err:?}");
            Vec::new()
        }
    }
}

/// Appends recent non-skipped listening history, preferring replayed and completed tracks.
fn append_recent_history(seeds: &mut Vec<Song>, seen_song_ids: &mut HashSet<String>) {
    let history = match get_listening_history(GetListeningHistoryRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(25),
            exclude_skipped: Some(true),
            exclude_dismissed: Some(true),
            ..Default::default()
        }),
    }) {
        Ok(history) => history,
        Err(err) => {
            warn!("Subsonic get_listening_history failed during recommendation seeding: {err:?}");
            return;
        }
    };

    let (preferred, other): (Vec<_>, Vec<_>) = history
        .entries
        .into_iter()
        .filter(|entry| !entry.skipped)
        .partition(|entry| entry.replayed || entry.completed);

    let mut added = 0usize;
    for entry in preferred.into_iter().chain(other) {
        if seeds.len() >= MAX_ANALYTICS_SEEDS || added >= MAX_RECENT_HISTORY_SEEDS {
            break;
        }
        if let Some(song) = entry.song {
            let dedup_key = seed_dedup_key(entry.song_id, &song);
            if dedup_key != "|" && seen_song_ids.insert(dedup_key) {
                seeds.push(song);
                added += 1;
            }
        }
    }
}

/// Appends synthetic artist seeds from top affinity artists when track seeds are sparse.
fn append_top_artist_seeds(seeds: &mut Vec<Song>) {
    let top_artists = match get_top_artists(GetTopArtistsRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(5),
            sort_by: Some(AnalyticsSortBy::Affinity as i32),
            exclude_skipped: Some(true),
            exclude_dismissed: Some(true),
            ..Default::default()
        }),
    }) {
        Ok(resp) => resp.artists,
        Err(err) => {
            warn!("Subsonic get_top_artists failed during recommendation seeding: {err:?}");
            return;
        }
    };
    for artist in top_artists {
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
                artist_name: (!artist.artist_name.is_empty()).then_some(artist.artist_name),
                ..Default::default()
            }],
            ..Default::default()
        });
    }
}

/// Builds seed songs from native-first and cross-provider affinity analytics and history.
pub fn build_analytics_seeds() -> Vec<Song> {
    let mut seeds = Vec::new();
    let mut seen_song_ids = HashSet::new();

    append_analytics_items(
        fetch_affinity_analytics(Some(PACKAGE_NAME), 15),
        &mut seeds,
        &mut seen_song_ids,
    );
    if seeds.len() < MAX_ANALYTICS_SEEDS {
        append_recent_history(&mut seeds, &mut seen_song_ids);
    }
    if seeds.len() < MAX_ANALYTICS_SEEDS {
        append_analytics_items(
            fetch_affinity_analytics(None, 15),
            &mut seeds,
            &mut seen_song_ids,
        );
    }
    if seeds.len() < 5 {
        append_top_artist_seeds(&mut seeds);
    }

    seeds
}

/// Loads up to `limit` top affinity genre names, preferring native Subsonic genres first.
pub fn load_top_genre_names(limit: u32) -> Vec<String> {
    let max_genres = limit as usize;
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for extension in [Some(PACKAGE_NAME), None] {
        if names.len() >= max_genres {
            break;
        }
        let resp = match get_top_genres(GetTopGenresRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(limit),
                sort_by: Some(AnalyticsSortBy::Affinity as i32),
                extension: extension.map(ToOwned::to_owned),
                exclude_skipped: Some(true),
                exclude_dismissed: Some(true),
                ..Default::default()
            }),
        }) {
            Ok(resp) => resp,
            Err(err) => {
                warn!("Subsonic get_top_genres failed during recommendation seeding: {err:?}");
                continue;
            }
        };
        for genre in resp.genres {
            if names.len() >= max_genres {
                break;
            }
            let trimmed = genre.genre_name.trim().to_owned();
            if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
                names.push(trimmed);
            }
        }
    }
    names
}
