//! Pure deduplication, ID normalization, and signal helpers for Jellyfin recommendations.

use std::collections::HashSet;

/// Default recommendation response limit when unspecified or zero.
pub const DEFAULT_RECOMMENDATIONS_LIMIT: usize = 30;
/// Maximum recommendation response limit allowed per request.
pub const MAX_RECOMMENDATIONS_LIMIT: usize = 50;

const KNOWN_PREFIXES: &[&str] = &[
    "extension://app.moosync.jellyfin.rs/",
    "extension://app.moosync.jellyfin.ts/",
    "extension://app.moosync.jellyfin/",
    "app.moosync.jellyfin.rs:",
    "app.moosync.jellyfin.ts:",
    "app.moosync.jellyfin:",
    "jellyfin:",
    "emby:",
];

/// Resolves the requested recommendation limit, defaulting to 30 and clamping to `[1, 50]`.
pub fn resolve_recommendation_limit(limit: Option<u32>) -> usize {
    match limit {
        Some(value) if value > 0 => (value as usize).clamp(1, MAX_RECOMMENDATIONS_LIMIT),
        _ => DEFAULT_RECOMMENDATIONS_LIMIT,
    }
}

/// Strips all known Jellyfin/Emby prefixes from a song ID for consistent exclusion matching.
pub fn normalize_jellyfin_song_id(raw: &str) -> String {
    let mut trimmed = raw.trim();
    loop {
        let mut changed = false;
        for prefix in KNOWN_PREFIXES {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                trimmed = rest.trim();
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }
    trimmed.to_owned()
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
    let norm_title = normalize_text(title.unwrap_or(""));
    let norm_artist = normalize_text(artist.unwrap_or(""));
    format!("{norm_title}|{norm_artist}")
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

/// Accepts a candidate recommendation if under `limit` and unseen by ID and identity key.
pub fn accept_unique_recommendation(
    raw_id: &str,
    identity_key: &str,
    seen_ids: &mut HashSet<String>,
    seen_keys: &mut HashSet<String>,
    current_len: usize,
    limit: usize,
) -> bool {
    if current_len >= limit {
        return false;
    }
    if !raw_id.is_empty() && seen_ids.contains(raw_id) {
        return false;
    }
    if identity_key != "|" && seen_keys.contains(identity_key) {
        return false;
    }
    if !raw_id.is_empty() {
        seen_ids.insert(raw_id.to_owned());
    }
    if identity_key != "|" {
        seen_keys.insert(identity_key.to_owned());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_rejects_duplicates_and_enforces_limit() {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        assert!(accept_unique_recommendation(
            "abc",
            "song 1|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "abc",
            "other|artist",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "def",
            "song 1|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "ghi",
            "song 2|artist 2",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "jkl",
            "song 3|artist 3",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }

    #[test]
    fn normalizes_ids_limits_keys_and_signals() {
        assert_eq!(resolve_recommendation_limit(None), 30);
        assert_eq!(resolve_recommendation_limit(Some(0)), 30);
        assert_eq!(resolve_recommendation_limit(Some(12)), 12);
        assert_eq!(resolve_recommendation_limit(Some(80)), 50);

        assert_eq!(
            normalize_jellyfin_song_id("app.moosync.jellyfin:deadbeef1234"),
            "deadbeef1234"
        );
        assert_eq!(
            normalize_jellyfin_song_id("app.moosync.jellyfin:jellyfin:deadbeef1234"),
            "deadbeef1234"
        );
        assert_eq!(
            normalize_identity_key(" Track   One | Artist\tOne "),
            Some("track one|artist one".to_string())
        );
        assert_eq!(normalize_identity_key(" | "), None);
        assert_eq!(
            history_fingerprint_piece(Some("   "), Some("  Track One ")),
            "Track One"
        );
        assert_eq!(
            history_fingerprint_piece(Some(" deadbeef1234 "), Some("Track One")),
            "deadbeef1234"
        );
        assert_eq!(history_fingerprint_piece(Some(""), None), "");
        assert!(is_eligible_analytics_seed(1, 2, 0, 1, 0));
        assert!(!is_eligible_analytics_seed(10, 0, 1, 1, -1));
    }
}
