//! Deduplication and Moosync analytics seed helpers for TIDAL recommendations.

pub mod helper;

use std::collections::HashSet;

use moosync_edk::{
    api::get_top_artists,
    types::{AnalyticsQueryOptions, GetTopArtistsRequest, Song},
};

use self::helper::{accept_unique_recommendation, format_song_identity_key};

pub const MAX_RECOMMENDATIONS: usize = 30;

pub struct RecommendationCollector {
    results: Vec<Song>,
    seen_ids: HashSet<String>,
    seen_keys: HashSet<String>,
    limit: usize,
}

impl RecommendationCollector {
    pub fn from_seeds(seeds: &[Song], limit: usize) -> Self {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        for song in seeds {
            if let Some(id) = song.song.as_ref().and_then(|s| s.id.as_deref()) {
                seen_ids.insert(id.to_string());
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

    pub fn is_full(&self) -> bool {
        self.results.len() >= self.limit
    }

    pub fn push_unique(&mut self, song: Song) {
        let raw_id = song
            .song
            .as_ref()
            .and_then(|s| s.id.as_deref())
            .unwrap_or("");
        let key = song_identity_key(&song);
        if accept_unique_recommendation(
            raw_id,
            &key,
            &mut self.seen_ids,
            &mut self.seen_keys,
            self.results.len(),
            self.limit,
        ) {
            self.results.push(song);
        }
    }

    pub fn into_songs(self) -> Vec<Song> {
        self.results
    }
}

fn song_identity_key(song: &Song) -> String {
    let title = song.song.as_ref().and_then(|s| s.title.as_deref());
    let artist = song.artists.first().and_then(|a| a.artist_name.as_deref());
    format_song_identity_key(title, artist)
}

pub fn collect_top_artist_names(max_artists: usize) -> Vec<String> {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    if let Ok(resp) = get_top_artists(GetTopArtistsRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(max_artists.max(1) as u32),
            ..Default::default()
        }),
    }) {
        for artist in resp.artists {
            let trimmed = artist.artist_name.trim().to_string();
            let norm = trimmed.to_lowercase();
            if !trimmed.is_empty() && seen.insert(norm) {
                names.push(trimmed);
            }
        }
    }
    names
}
