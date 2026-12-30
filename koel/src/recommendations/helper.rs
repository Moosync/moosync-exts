//! Pure helpers for Koel ownership validation, recommendation limits, and deduplication.

use std::collections::{HashSet, VecDeque};

/// Default recommendation response limit when unspecified or zero.
pub const DEFAULT_RECOMMENDATIONS_LIMIT: usize = 30;
/// Maximum recommendation response limit allowed per request.
pub const MAX_RECOMMENDATIONS_LIMIT: usize = 50;
/// Koel extension package identifier used for ownership checks.
pub const PACKAGE_NAME: &str = "app.moosync.koel";
const PACKAGE_PREFIX: &str = "app.moosync.koel:";
const PLAYBACK_URL_PREFIX: &str = "extension://app.moosync.koel/";

/// Resolves the requested recommendation limit, defaulting to 30 and clamping to `[1, 50]`.
pub fn resolve_recommendation_limit(limit: Option<u32>) -> usize {
    match limit {
        Some(value) if value > 0 => (value as usize).clamp(1, MAX_RECOMMENDATIONS_LIMIT),
        _ => DEFAULT_RECOMMENDATIONS_LIMIT,
    }
}

/// Strips Koel package and extension playback prefixes from a song ID.
pub fn strip_koel_song_id(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_pkg = trimmed.strip_prefix(PACKAGE_PREFIX).unwrap_or(trimmed);
    without_pkg
        .strip_prefix(PLAYBACK_URL_PREFIX)
        .unwrap_or(without_pkg)
        .trim()
        .to_string()
}

/// Returns `true` when metadata proves the track belongs to Koel rather than a foreign provider.
pub fn is_koel_song(
    id: Option<&str>,
    extension: Option<&str>,
    playback_url: Option<&str>,
) -> bool {
    if matches!(extension, Some(PACKAGE_NAME) | Some("koel")) {
        return true;
    }
    if id.is_some_and(|raw| raw.trim().starts_with(PACKAGE_PREFIX)) {
        return true;
    }
    if playback_url.is_some_and(|url| {
        let trimmed = url.trim();
        trimmed.starts_with(PLAYBACK_URL_PREFIX) || trimmed.starts_with(PACKAGE_PREFIX)
    }) {
        return true;
    }
    false
}

/// Extracts the raw Koel track ID only when the song is strictly Koel-owned.
pub fn extract_owned_koel_song_id(
    id: Option<&str>,
    extension: Option<&str>,
    playback_url: Option<&str>,
) -> Option<String> {
    if !is_koel_song(id, extension, playback_url) {
        return None;
    }
    let koel_playback = playback_url.map(str::trim).filter(|url| {
        url.starts_with(PLAYBACK_URL_PREFIX) || url.starts_with(PACKAGE_PREFIX)
    });
    let raw = koel_playback.or_else(|| id.map(str::trim).filter(|s| !s.is_empty()))?;
    let stripped = strip_koel_song_id(raw);
    (!stripped.is_empty()).then_some(stripped)
}

/// Extracts a Koel-owned entity ID (artist or album) only when explicitly Koel-owned.
pub fn extract_owned_koel_entity_id(id: Option<&str>, extension: Option<&str>) -> Option<String> {
    let raw = id.map(str::trim).filter(|s| !s.is_empty())?;
    if let Some(stripped) = raw.strip_prefix(PACKAGE_PREFIX) {
        let clean = stripped.trim();
        return (!clean.is_empty()).then(|| clean.to_string());
    }
    if matches!(extension, Some(PACKAGE_NAME) | Some("koel")) {
        return Some(raw.to_string());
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
    fn strictly_validates_koel_song_ownership() {
        assert_eq!(
            extract_owned_koel_song_id(
                Some("app.moosync.koel:01a1fced-ebca"),
                None,
                None
            ),
            Some("01a1fced-ebca".to_string())
        );
        assert_eq!(
            extract_owned_koel_song_id(
                Some("01a1fced-ebca"),
                Some("app.moosync.koel"),
                Some("extension://app.moosync.koel/01a1fced-ebca")
            ),
            Some("01a1fced-ebca".to_string())
        );
        assert_eq!(
            extract_owned_koel_song_id(
                Some("01a1fced-ebca"),
                Some("app.moosync.koel"),
                Some("http://localhost:8000/play/01a1fced-ebca?t=tok")
            ),
            Some("01a1fced-ebca".to_string())
        );
        assert_eq!(
            extract_owned_koel_song_id(
                Some("app.moosync.koel:01a1fced-ebca"),
                None,
                Some("https://cdn.example.com/stream.mp3")
            ),
            Some("01a1fced-ebca".to_string())
        );
        assert_eq!(
            extract_owned_koel_song_id(
                Some("spotify:track:12345"),
                Some("app.moosync.spotify"),
                None
            ),
            None
        );
        assert_eq!(
            extract_owned_koel_song_id(Some("plain-foreign-uuid"), None, None),
            None
        );
        assert!(!is_koel_song(
            Some("app.moosync.subsonic:abc"),
            Some("app.moosync.subsonic"),
            Some("extension://app.moosync.subsonic/abc")
        ));
    }

    #[test]
    fn normalizes_limits_keys_and_deduplicates() {
        assert_eq!(resolve_recommendation_limit(None), 30);
        assert_eq!(resolve_recommendation_limit(Some(0)), 30);
        assert_eq!(resolve_recommendation_limit(Some(20)), 20);
        assert_eq!(resolve_recommendation_limit(Some(80)), 50);

        assert_eq!(
            normalize_identity_key("  Moosync   Track | Test\tArtist "),
            Some("moosync track|test artist".to_string())
        );
        assert_eq!(normalize_identity_key("|"), None);

        assert!(is_eligible_analytics_seed(0, 0, 1, 0, 0));
        assert!(!is_eligible_analytics_seed(5, 0, 1, 0, -1));

        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        assert!(accept_unique_recommendation(
            "id-1",
            "t1|a1",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id-1",
            "t2|a2",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id-2",
            "t1|a1",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "id-3",
            "t3|a3",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id-4",
            "t4|a4",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }

    #[test]
    fn interleaves_groups_and_fingerprints_non_empty_pieces() {
        assert_eq!(
            interleave_groups(vec![vec![1, 2], vec![10, 20, 30], vec![100]]),
            vec![1, 10, 100, 2, 20, 30]
        );
        assert_eq!(
            history_fingerprint_piece(Some(""), Some("Koel Track")),
            "Koel Track"
        );
        assert_eq!(
            history_fingerprint_piece(Some("   "), Some("  Koel Track ")),
            "Koel Track"
        );
        assert_eq!(
            history_fingerprint_piece(Some(" app.moosync.koel:1 "), Some("Koel Track")),
            "app.moosync.koel:1"
        );
        assert_eq!(history_fingerprint_piece(Some("   "), Some("   ")), "");
        assert_eq!(history_fingerprint_piece(None, None), "");
    }
}
