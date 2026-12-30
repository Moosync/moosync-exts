//! Pure helpers for Spotify recommendation seeding, ID validation, and deduplication.

use std::collections::HashSet;

/// Default recommendation response limit when unspecified or zero.
pub const DEFAULT_RECOMMENDATIONS_LIMIT: usize = 30;
/// Maximum recommendation response limit allowed per request.
pub const MAX_RECOMMENDATIONS_LIMIT: usize = 50;

/// Resolves the requested recommendation limit, defaulting to 30 and clamping to `[1, 50]`.
pub fn resolve_recommendation_limit(limit: Option<u32>) -> usize {
    match limit {
        Some(value) if value > 0 => (value as usize).clamp(1, MAX_RECOMMENDATIONS_LIMIT),
        _ => DEFAULT_RECOMMENDATIONS_LIMIT,
    }
}

/// Extracts the raw Spotify ID by stripping package and `spotify:` URI prefixes.
pub fn extract_spotify_raw_id(id: &str) -> String {
    let trimmed = id.trim();
    let without_ext = trimmed
        .strip_prefix("app.moosync.spotify:")
        .unwrap_or(trimmed);
    without_ext
        .strip_prefix("spotify:track:")
        .or_else(|| without_ext.strip_prefix("spotify:artist:"))
        .or_else(|| without_ext.strip_prefix("spotify:album:"))
        .or_else(|| without_ext.strip_prefix("spotify:playlist:"))
        .or_else(|| without_ext.strip_prefix("spotify:"))
        .unwrap_or(without_ext)
        .trim()
        .to_string()
}

/// Returns `true` when `id` is a 22-character ASCII base62 Spotify identifier.
pub fn is_base62_spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Extracts a validated Spotify ID when `id` is explicitly Spotify-prefixed or 22-char base62.
pub fn extract_known_spotify_id(id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("app.moosync.spotify:") || trimmed.starts_with("spotify:") {
        let raw = extract_spotify_raw_id(trimmed);
        return (!raw.is_empty() && raw.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(raw);
    }
    if is_base62_spotify_id(trimmed) {
        return Some(trimmed.to_string());
    }
    None
}

/// Extracts a validated 22-character base62 Spotify track ID for SpotApi skip lists.
pub fn extract_spotify_base62_id(id: &str) -> Option<String> {
    extract_known_spotify_id(id).filter(|raw| is_base62_spotify_id(raw))
}

/// Builds a direct Spotify track or artist URI only when an ID validates as a Spotify ID.
pub fn extract_direct_seed_uri(song_id: Option<&str>, artist_id: Option<&str>) -> Option<String> {
    if let Some(raw_track) = song_id.and_then(extract_known_spotify_id) {
        return Some(format!("spotify:track:{raw_track}"));
    }
    if let Some(raw_artist) = artist_id.and_then(extract_known_spotify_id) {
        return Some(format!("spotify:artist:{raw_artist}"));
    }
    None
}

/// Collects deduplicated 22-char base62 Spotify track IDs from exclusions and related songs.
pub fn collect_skip_track_ids(
    exclude_song_ids: &[String],
    related_song_ids: &[String],
    max: usize,
) -> Vec<String> {
    let mut skip_ids = Vec::new();
    let mut seen = HashSet::new();
    for raw in exclude_song_ids.iter().chain(related_song_ids.iter()) {
        if skip_ids.len() >= max {
            break;
        }
        if let Some(valid_id) = extract_spotify_base62_id(raw)
            && seen.insert(valid_id.clone())
        {
            skip_ids.push(valid_id);
        }
    }
    skip_ids
}

/// Returns `true` when two artist names match case-insensitively after trimming.
pub fn artist_name_matches(candidate: &str, target: &str) -> bool {
    let candidate = candidate.trim();
    let target = target.trim();
    !candidate.is_empty() && !target.is_empty() && candidate.to_lowercase() == target.to_lowercase()
}

/// Collapses whitespace and lowercases metadata text to match host key normalization.
fn normalize_text(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Formats a normalized `title|artist` deduplication key.
pub fn format_song_identity_key(title: Option<&str>, artist: Option<&str>) -> String {
    let title = normalize_text(title.unwrap_or(""));
    let artist = normalize_text(artist.unwrap_or(""));
    format!("{title}|{artist}")
}

/// Normalizes an incoming `title|artist` exclusion entry, returning `None` if empty.
pub fn normalize_identity_key(raw: &str) -> Option<String> {
    let (title, artist) = raw.split_once('|').unwrap_or((raw, ""));
    let normalized = format_song_identity_key(Some(title), Some(artist));
    (normalized != "|").then_some(normalized)
}

/// Selects the first non-empty seed identifier (`id` then `title`) for cache fingerprinting.
pub fn history_fingerprint_piece<'a>(id: Option<&'a str>, title: Option<&'a str>) -> &'a str {
    id.map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| title.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("")
}

/// Builds a deterministic fingerprint from up to 15 ordered seed identifiers.
pub fn history_fingerprint_from_pieces<'a>(pieces: impl Iterator<Item = &'a str>) -> String {
    pieces.take(15).collect::<Vec<_>>().join(",")
}

/// Returns `true` when analytics indicate strong positive engagement (playlist add, replay, or upvote).
pub fn has_strong_positive_signal(
    playlist_add_count: i64,
    replay_count: i64,
    feedback: i32,
) -> bool {
    playlist_add_count > 0 || replay_count > 0 || feedback > 0
}

/// Returns `true` when an analytics track is eligible to seed recommendations.
pub fn is_eligible_analytics_seed(
    play_count: i64,
    skip_count: i64,
    playlist_add_count: i64,
    replay_count: i64,
    feedback: i32,
) -> bool {
    if feedback < 0 {
        return false;
    }
    has_strong_positive_signal(playlist_add_count, replay_count, feedback)
        || play_count > skip_count
}

/// Interleaves two lists round-robin so both recommendation sources remain represented.
pub fn interleave_lists<T>(primary: Vec<T>, secondary: Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(primary.len() + secondary.len());
    let mut left = primary.into_iter();
    let mut right = secondary.into_iter();
    loop {
        match (left.next(), right.next()) {
            (Some(a), Some(b)) => {
                out.push(a);
                out.push(b);
            }
            (Some(a), None) => {
                out.push(a);
                out.extend(left);
                break;
            }
            (None, Some(b)) => {
                out.push(b);
                out.extend(right);
                break;
            }
            (None, None) => break,
        }
    }
    out
}

/// Accepts a candidate recommendation if under `limit` and unseen by ID and `title|artist`.
pub fn accept_unique_recommendation(
    raw_id: &str,
    key: &str,
    seen_ids: &mut HashSet<String>,
    seen_keys: &mut HashSet<String>,
    current_len: usize,
    limit: usize,
) -> bool {
    if current_len >= limit {
        return false;
    }
    if (!raw_id.is_empty() && seen_ids.contains(raw_id))
        || (key != "|" && seen_keys.contains(key))
    {
        return false;
    }
    if !raw_id.is_empty() {
        seen_ids.insert(raw_id.to_string());
    }
    if key != "|" {
        seen_keys.insert(key.to_string());
    }
    true
}
