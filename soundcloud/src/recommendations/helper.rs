//! Pure helpers for SoundCloud recommendation ID validation, blending, and deduplication.

use std::collections::{HashSet, VecDeque};

/// Default recommendation response limit when unspecified or zero.
pub const DEFAULT_RECOMMENDATIONS_LIMIT: usize = 30;
/// Maximum recommendation response limit allowed per request.
pub const MAX_RECOMMENDATIONS_LIMIT: usize = 50;
const EXTENSION_PACKAGE_NAME: &str = "app.moosync.soundcloud";
const PACKAGE_PREFIX: &str = "app.moosync.soundcloud:";

/// Resolves the requested recommendation limit, defaulting to 30 and clamping to `[1, 50]`.
pub fn resolve_recommendation_limit(limit: Option<u32>) -> usize {
    match limit {
        Some(value) if value > 0 => (value as usize).clamp(1, MAX_RECOMMENDATIONS_LIMIT),
        _ => DEFAULT_RECOMMENDATIONS_LIMIT,
    }
}

/// Strips the SoundCloud package prefix from a song ID for exclusion matching.
pub fn extract_soundcloud_raw_id(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix(PACKAGE_PREFIX)
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}

/// Extracts a numeric SoundCloud track ID only when ownership is explicitly SoundCloud.
pub fn extract_owned_soundcloud_track_id(id: Option<&str>, extension: Option<&str>) -> Option<i64> {
    let raw_id = id.map(str::trim).filter(|s| !s.is_empty())?;
    if let Some(stripped) = raw_id.strip_prefix(PACKAGE_PREFIX) {
        return stripped.trim().parse::<i64>().ok().filter(|v| *v > 0);
    }
    if extension == Some(EXTENSION_PACKAGE_NAME) {
        return raw_id.parse::<i64>().ok().filter(|v| *v > 0);
    }
    None
}

/// Collapses whitespace and lowercases metadata text to match host key normalization.
pub fn normalize_text(raw: &str) -> String {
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

/// Interleaves multiple seed track lists round-robin so no single seed dominates results.
pub fn interleave_groups<T>(groups: Vec<Vec<T>>) -> Vec<T> {
    let total: usize = groups.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(total);
    let mut queues: Vec<VecDeque<T>> = groups
        .into_iter()
        .filter(|g| !g.is_empty())
        .map(VecDeque::from)
        .collect();
    loop {
        let mut progressed = false;
        for queue in &mut queues {
            if let Some(item) = queue.pop_front() {
                out.push(item);
                progressed = true;
            }
        }
        if !progressed {
            break;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_strict_soundcloud_id_ownership() {
        assert_eq!(
            extract_owned_soundcloud_track_id(Some("app.moosync.soundcloud:12345"), None),
            Some(12345)
        );
        assert_eq!(
            extract_owned_soundcloud_track_id(Some("12345"), Some("app.moosync.soundcloud")),
            Some(12345)
        );
        assert_eq!(
            extract_owned_soundcloud_track_id(Some("92712705"), None),
            None
        );
        assert_eq!(
            extract_owned_soundcloud_track_id(Some("92712705"), Some("app.moosync.tidal")),
            None
        );
        assert_eq!(
            extract_owned_soundcloud_track_id(
                Some("app.moosync.apple.music:269573364"),
                Some("app.moosync.apple.music")
            ),
            None
        );
        assert_eq!(
            extract_owned_soundcloud_track_id(Some("app.moosync.soundcloud:0"), None),
            None
        );
    }

    #[test]
    fn normalizes_limits_keys_and_deduplicates() {
        assert_eq!(resolve_recommendation_limit(None), 30);
        assert_eq!(resolve_recommendation_limit(Some(0)), 30);
        assert_eq!(resolve_recommendation_limit(Some(10)), 10);
        assert_eq!(resolve_recommendation_limit(Some(100)), 50);

        assert_eq!(
            extract_soundcloud_raw_id("app.moosync.soundcloud:998877"),
            "998877"
        );
        assert_eq!(
            normalize_identity_key("  Night   Drive | Synth\tWave "),
            Some("night drive|synth wave".to_string())
        );
        assert_eq!(normalize_identity_key("|"), None);

        assert!(is_eligible_analytics_seed(0, 0, 0, 1, 0));
        assert!(!is_eligible_analytics_seed(10, 0, 1, 1, -1));

        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        assert!(accept_unique_recommendation(
            "1",
            "a|b",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "1",
            "c|d",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "2",
            "a|b",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "3",
            "c|d",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "4",
            "e|f",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }

    #[test]
    fn interleaves_groups_and_lists() {
        assert_eq!(
            interleave_groups(vec![vec![1, 2], vec![10, 20, 30], vec![100]]),
            vec![1, 10, 100, 2, 20, 30]
        );
        assert_eq!(interleave_lists(vec![1, 3], vec![2, 4, 6]), vec![1, 2, 3, 4, 6]);
        assert_eq!(
            history_fingerprint_piece(Some(""), Some("Night Drive")),
            "Night Drive"
        );
        assert_eq!(
            history_fingerprint_piece(Some("   "), Some("  Night Drive ")),
            "Night Drive"
        );
        assert_eq!(
            history_fingerprint_piece(Some(" app.moosync.soundcloud:70001 "), Some("Night Drive")),
            "app.moosync.soundcloud:70001"
        );
        assert_eq!(history_fingerprint_piece(Some("   "), Some("   ")), "");
        assert_eq!(history_fingerprint_piece(None, None), "");
    }
}
