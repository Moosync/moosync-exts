//! Recommendation collector, diversity sampling, and analytics seeding for Last.fm.

pub mod helper;

use std::collections::HashSet;
use std::ptr;
use std::time::Duration;

use moosync_edk::{
    api::{duration_to_proto, get_analytics, get_listening_history, get_top_artists},
    types::{
        AnalyticsQueryOptions, AnalyticsSortBy, Artist, GetAnalyticsRequest,
        GetListeningHistoryRequest, GetTopArtistsRequest, InnerSong, Song, SongAnalytics,
        SongType,
    },
    warn,
};

pub use helper::{
    format_song_identity_key, interleave_groups, interleave_lists, normalize_identity_key,
    normalize_lastfm_song_id, resolve_recommendation_limit, select_best_cover_url,
    synthesize_song_id,
};

const PACKAGE_NAME: &str = "app.moosync.lastfm";
const MAX_ANALYTICS_SEEDS: usize = 15;
const MAX_RECENT_HISTORY_SEEDS: usize = 5;

/// Request-scoped exclusions and limit for Last.fm recommendations.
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
            let normalized = normalize_lastfm_song_id(excluded_id);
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

    /// Counts how many candidate tracks pass seed, exclusion, and duplicate checks up to `limit`.
    pub fn count_usable(
        songs: &[Song],
        seed_songs: &[Song],
        opts: &RecommendationOptions<'_>,
    ) -> usize {
        let mut collector = Self::from_request(seed_songs, opts);
        for song in songs {
            if collector.is_full() {
                break;
            }
            let raw_id = song_raw_id(song).unwrap_or_default();
            let key = song_identity_key(song);
            if helper::accept_unique_recommendation(
                &raw_id,
                &key,
                &mut collector.seen_ids,
                &mut collector.seen_keys,
                collector.results.len(),
                collector.limit,
            ) {
                collector.results.push(Song::default());
            }
        }
        collector.results.len()
    }

    /// Returns `true` when the collector has reached its configured item limit.
    pub fn is_full(&self) -> bool {
        self.results.len() >= self.limit
    }

    /// Appends `song` if under limit and unseen by ID or `title|artist`.
    pub fn push_unique(&mut self, song: Song) {
        let raw_id = song_raw_id(&song).unwrap_or_default();
        let key = song_identity_key(&song);
        if helper::accept_unique_recommendation(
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

/// Extracts the normalized raw ID from `song` if present and non-empty.
pub fn song_raw_id(song: &Song) -> Option<String> {
    song.song
        .as_ref()
        .and_then(|s| s.id.as_deref())
        .map(normalize_lastfm_song_id)
        .filter(|id| !id.is_empty())
}

/// Builds the normalized `title|artist` identity key for `song`.
pub fn song_identity_key(song: &Song) -> String {
    let title = song.song.as_ref().and_then(|s| s.title.as_deref());
    let artist = song.artists.first().and_then(|a| a.artist_name.as_deref());
    format_song_identity_key(title, artist)
}

/// Extracts cleaned `(artist, title)` strings from a seed `Song`.
pub fn seed_artist_and_title(song: &Song) -> (Option<String>, Option<String>) {
    let artist = song
        .artists
        .first()
        .and_then(|a| a.artist_name.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown artist"))
        .map(ToOwned::to_owned);
    let title = song
        .song
        .as_ref()
        .and_then(|s| s.title.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    (artist, title)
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

/// Builds a stable fingerprint summarizing the ordered list of seed songs.
pub fn history_fingerprint(songs: &[Song]) -> String {
    helper::history_fingerprint_from_pieces(songs.iter().map(|song| {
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
            warn!("Last.fm get_analytics failed during recommendation seeding: {err:?}");
            Vec::new()
        }
    }
}

/// Appends non-skipped recent listening history, preferring replayed and completed tracks.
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
            warn!("Last.fm get_listening_history failed during recommendation seeding: {err:?}");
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
            warn!("Last.fm get_top_artists failed during recommendation seeding: {err:?}");
            return;
        }
    };
    for artist in top_artists {
        if artist.artist_name.trim().is_empty() && artist.artist_id.trim().is_empty() {
            continue;
        }
        seeds.push(Song {
            song: Some(InnerSong {
                title: None,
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

/// Builds Explore seed songs from affinity analytics, recent history, and top artists.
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

/// Converts a Last.fm track record into a Moosync `Song` with deterministic ID and cover filtering.
pub fn map_lastfm_track(
    title: String,
    artist_name: String,
    artist_mbid: Option<String>,
    mbid: Option<String>,
    url: Option<String>,
    duration_secs: Option<u64>,
    cover_url: Option<String>,
) -> Song {
    let id = synthesize_song_id(mbid.as_deref(), &artist_name, &title);
    let duration = duration_secs
        .filter(|secs| *secs > 0)
        .map(|secs| duration_to_proto(Duration::from_secs(secs)));

    Song {
        song: Some(InnerSong {
            id: Some(id),
            title: Some(title),
            duration,
            r#type: SongType::Url as i32,
            url: url.filter(|u| !u.trim().is_empty()),
            song_cover_path_high: cover_url,
            ..Default::default()
        }),
        album: None,
        artists: vec![Artist {
            artist_id: artist_mbid.filter(|m| !m.trim().is_empty()),
            artist_name: Some(artist_name),
            ..Default::default()
        }],
        genre: Vec::new(),
    }
}
