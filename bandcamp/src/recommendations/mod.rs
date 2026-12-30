//! Deduplication, diversity sampling, and analytics seed collection for Bandcamp recommendations.

pub mod helper;

use std::collections::HashSet;
use std::ptr;

use moosync_edk::{
    api::{get_analytics, get_listening_history, get_top_artists, get_top_genres},
    types::{
        AnalyticsQueryOptions, AnalyticsSortBy, GetAnalyticsRequest, GetListeningHistoryRequest,
        GetTopArtistsRequest, GetTopGenresRequest, Song, SongAnalytics,
    },
    warn,
};

pub use self::helper::{
    accept_unique_recommendation, discover_tralbum_type, format_song_identity_key,
    normalize_bandcamp_song_id, normalize_genre_tag, normalize_identity_key,
    resolve_recommendation_limit,
};
use crate::matching::PACKAGE_NAME;

const MAX_ANALYTICS_SEEDS: usize = 15;
const MAX_RECENT_HISTORY_SEEDS: usize = 5;

/// Request-scoped exclusions and limit for Bandcamp recommendations.
pub struct RecommendationOptions<'a> {
    pub exclude_song_ids: &'a [String],
    pub exclude_titles_artists: &'a [String],
    pub limit: usize,
}

/// Deduplicating accumulator pre-seeded with seed songs and host exclusions.
pub struct RecommendationCollector {
    results: Vec<Song>,
    seen_ids: HashSet<String>,
    seen_keys: HashSet<String>,
    limit: usize,
}

impl RecommendationCollector {
    /// Creates a collector pre-seeded with `seeds` and request exclusions.
    pub fn from_request(seeds: &[Song], opts: &RecommendationOptions<'_>) -> Self {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        for song in seeds {
            if let Some(id) = song.song.as_ref().and_then(|s| s.id.as_deref()) {
                let normalized = normalize_bandcamp_song_id(id);
                if !normalized.is_empty() {
                    seen_ids.insert(normalized);
                }
            }
            let key = song_identity_key(song);
            if key != "|" {
                seen_keys.insert(key);
            }
        }
        for excluded_id in opts.exclude_song_ids {
            let normalized = normalize_bandcamp_song_id(excluded_id);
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
        seeds: &[Song],
        opts: &RecommendationOptions<'_>,
    ) -> Vec<Song> {
        let mut collector = Self::from_request(seeds, opts);
        for song in songs {
            if collector.is_full() {
                break;
            }
            collector.push_unique(song);
        }
        collector.into_songs()
    }

    /// Returns `true` when the collector has reached its configured limit.
    pub fn is_full(&self) -> bool {
        self.results.len() >= self.limit
    }

    /// Appends `song` if under limit and unseen by ID or `title|artist`.
    pub fn push_unique(&mut self, song: Song) {
        let raw_id = song
            .song
            .as_ref()
            .and_then(|s| s.id.as_deref())
            .map(normalize_bandcamp_song_id)
            .unwrap_or_default();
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

    /// Consumes the collector and returns the accumulated recommendations.
    pub fn into_songs(self) -> Vec<Song> {
        self.results
    }
}

/// Computes the normalized `title|artist` identity key for `song`.
fn song_identity_key(song: &Song) -> String {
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

/// Builds a deterministic fingerprint summarizing the ordered list of seed songs.
pub fn history_fingerprint(songs: &[Song]) -> String {
    helper::history_fingerprint_from_pieces(songs.iter().map(|song| {
        let inner = song.song.as_ref();
        helper::history_fingerprint_piece(
            inner.and_then(|s| s.id.as_deref()),
            inner.and_then(|s| s.title.as_deref()),
        )
    }))
}

/// Extracts up to `max_tags` unique normalized genre slugs from `songs`.
pub fn extract_genre_tags_from_songs(songs: &[Song], max_tags: usize) -> Vec<String> {
    let mut tags = Vec::new();
    let mut seen = HashSet::new();
    for song in sample_diverse_seeds(songs, songs.len().min(12)) {
        for genre in &song.genre {
            if tags.len() >= max_tags {
                return tags;
            }
            if let Some(name) = genre.genre_name.as_deref()
                && let Some(slug) = normalize_genre_tag(name)
                && seen.insert(slug.clone())
            {
                tags.push(slug);
            }
        }
    }
    tags
}

/// Extracts up to `max_artists` distinct artist names from `songs`.
pub fn extract_artist_names_from_songs(songs: &[Song], max_artists: usize) -> Vec<String> {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for song in sample_diverse_seeds(songs, max_artists.saturating_mul(2).max(1)) {
        if names.len() >= max_artists {
            break;
        }
        if let Some(name) = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .map(str::trim)
            .filter(|n| !n.is_empty())
            && seen.insert(name.to_lowercase())
        {
            names.push(name.to_owned());
        }
    }
    names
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
            warn!("Bandcamp get_analytics failed during recommendation seeding: {err:?}");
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
            warn!("Bandcamp get_listening_history failed during recommendation seeding: {err:?}");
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

/// Builds Explore seed songs from native-first and cross-provider affinity analytics and history.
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

    seeds
}

/// Collects normalized genre tags from native-first and cross-provider affinity analytics.
pub fn collect_genre_seeds(max_tags: usize) -> Vec<String> {
    let mut tags = Vec::new();
    let mut seen = HashSet::new();
    for extension in [Some(PACKAGE_NAME), None] {
        if tags.len() >= max_tags {
            break;
        }
        let resp = match get_top_genres(GetTopGenresRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(max_tags.max(1) as u32),
                sort_by: Some(AnalyticsSortBy::Affinity as i32),
                extension: extension.map(ToOwned::to_owned),
                exclude_skipped: Some(true),
                exclude_dismissed: Some(true),
                ..Default::default()
            }),
        }) {
            Ok(resp) => resp,
            Err(err) => {
                warn!("Bandcamp get_top_genres failed during recommendation seeding: {err:?}");
                continue;
            }
        };
        for genre in resp.genres {
            if tags.len() >= max_tags {
                break;
            }
            if let Some(slug) = normalize_genre_tag(&genre.genre_name)
                && seen.insert(slug.clone())
            {
                tags.push(slug);
            }
        }
    }
    tags
}

/// Collects top affinity artist names (native Bandcamp first, then cross-provider).
pub fn collect_artist_seeds(max_artists: usize) -> Vec<String> {
    let mut artists = Vec::new();
    let mut seen = HashSet::new();
    for extension in [Some(PACKAGE_NAME), None] {
        if artists.len() >= max_artists {
            break;
        }
        let resp = match get_top_artists(GetTopArtistsRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(max_artists.max(1) as u32),
                sort_by: Some(AnalyticsSortBy::Affinity as i32),
                extension: extension.map(ToOwned::to_owned),
                exclude_skipped: Some(true),
                exclude_dismissed: Some(true),
                ..Default::default()
            }),
        }) {
            Ok(resp) => resp,
            Err(err) => {
                warn!("Bandcamp get_top_artists failed during recommendation seeding: {err:?}");
                continue;
            }
        };
        for artist in resp.artists {
            if artists.len() >= max_artists {
                break;
            }
            let name = artist.artist_name.trim().to_string();
            let norm = name.to_lowercase();
            if !name.is_empty() && seen.insert(norm) {
                artists.push(name);
            }
        }
    }
    artists
}
