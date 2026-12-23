//! Seed collection, diversity sampling, and deduplication for Subsonic recommendations.

pub mod helper;

use std::collections::HashSet;
use std::ptr;

use moosync_edk::{
    api::{get_analytics, get_listening_history, get_top_artists, get_top_genres},
    types::{
        AnalyticsQueryOptions, Artist, GetAnalyticsRequest, GetListeningHistoryRequest,
        GetTopArtistsRequest, GetTopGenresRequest, InnerSong, Song,
    },
};

use self::helper::{accept_unique_recommendation, format_song_identity_key};
use crate::mapper::song_raw_id;
use crate::matching::history_fingerprint_from_pieces;

pub const MAX_RECOMMENDATIONS: usize = 30;

pub struct RecommendationCollector {
    results: Vec<Song>,
    seen_ids: HashSet<String>,
    seen_keys: HashSet<String>,
    limit: usize,
}

impl RecommendationCollector {
    /// Creates a collector pre-seeded with `seed_songs` so seeds are excluded from results.
    ///
    /// # Examples
    /// ```ignore
    /// let mut collector = RecommendationCollector::from_seeds(&seeds, MAX_RECOMMENDATIONS);
    /// collector.extend_unique(similar_songs);
    /// let songs = collector.into_songs();
    /// ```
    pub fn from_seeds(seed_songs: &[Song], limit: usize) -> Self {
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
        Self {
            results: Vec::new(),
            seen_ids,
            seen_keys,
            limit,
        }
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
        song.song
            .as_ref()
            .and_then(|s| s.id.as_deref().or(s.title.as_deref()))
            .unwrap_or("")
    }))
}

/// Builds seed songs from Moosync listening history, analytics, and top artists.
pub fn build_analytics_seeds() -> Vec<Song> {
    let mut seeds = Vec::new();
    let mut seen_song_ids = HashSet::new();

    if let Ok(history) = get_listening_history(GetListeningHistoryRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(25),
            ..Default::default()
        }),
    }) {
        for entry in history.entries {
            if !entry.skipped
                && let Some(song) = entry.song
                && seen_song_ids.insert(entry.song_id)
            {
                seeds.push(song);
            }
        }
    }

    if seeds.len() < 15
        && let Ok(analytics) = get_analytics(GetAnalyticsRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(15),
                ..Default::default()
            }),
        })
    {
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

    if seeds.len() < 5
        && let Ok(top_artists) = get_top_artists(GetTopArtistsRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(5),
                ..Default::default()
            }),
        })
    {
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
                    artist_name: (!artist.artist_name.is_empty()).then_some(artist.artist_name),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
    }

    seeds
}

/// Loads up to `limit` non-empty top genre names from Moosync analytics.
pub fn load_top_genre_names(limit: u32) -> Vec<String> {
    let Ok(resp) = get_top_genres(GetTopGenresRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(limit),
            ..Default::default()
        }),
    }) else {
        return Vec::new();
    };
    resp.genres
        .into_iter()
        .map(|genre| genre.genre_name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}
