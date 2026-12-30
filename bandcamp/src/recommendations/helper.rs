//! Pure deduplication, tag normalization, and signal helpers for Bandcamp recommendations.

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

/// Normalizes a Bandcamp or cross-provider song ID by stripping the Bandcamp package prefix.
pub fn normalize_bandcamp_song_id(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix("app.moosync.bandcamp:")
        .unwrap_or(trimmed)
        .to_owned()
}

/// Normalizes a genre name into a Bandcamp Discover tag slug (lowercase, hyphenated).
pub fn normalize_genre_tag(raw: &str) -> Option<String> {
    let slug = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    (!slug.is_empty()).then_some(slug)
}

/// Maps a Bandcamp Discover `item_type` (`"a"`, `"s"`, `"t"`, `"track"`) to a tralbum type char.
pub fn discover_tralbum_type(item_type: Option<&str>) -> char {
    match item_type.map(str::trim) {
        Some("t" | "s" | "track") => 't',
        _ => 'a',
    }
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
    fn dedup_rejects_duplicate_id_and_identity_key() {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();

        assert!(accept_unique_recommendation(
            "t1",
            "song a|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "t1",
            "song b|artist 2",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "t2",
            "song a|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "t3",
            "song c|artist 3",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "t4",
            "song d|artist 4",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }

    #[test]
    fn normalizes_tags_ids_limits_and_signals() {
        assert_eq!(resolve_recommendation_limit(None), 30);
        assert_eq!(resolve_recommendation_limit(Some(0)), 30);
        assert_eq!(resolve_recommendation_limit(Some(8)), 8);
        assert_eq!(resolve_recommendation_limit(Some(100)), 50);

        assert_eq!(
            normalize_bandcamp_song_id("app.moosync.bandcamp:track:1:a:2:3"),
            "track:1:a:2:3"
        );
        assert_eq!(
            normalize_genre_tag("  Post   Rock  "),
            Some("post-rock".to_string())
        );
        assert_eq!(normalize_genre_tag("   "), None);
        assert_eq!(
            normalize_identity_key(" Awake   Now | Tycho   Band "),
            Some("awake now|tycho band".to_string())
        );
        assert_eq!(discover_tralbum_type(Some("a")), 'a');
        assert_eq!(discover_tralbum_type(Some("s")), 't');
        assert_eq!(discover_tralbum_type(Some("t")), 't');
        assert_eq!(discover_tralbum_type(Some("track")), 't');
        assert_eq!(discover_tralbum_type(None), 'a');
        assert_eq!(normalize_identity_key("|"), None);
        assert_eq!(
            history_fingerprint_piece(Some("   "), Some("  Awake Now ")),
            "Awake Now"
        );
        assert_eq!(
            history_fingerprint_piece(Some(" track:1:a:2:3 "), Some("Awake Now")),
            "track:1:a:2:3"
        );
        assert_eq!(history_fingerprint_piece(Some(""), None), "");
        assert!(is_eligible_analytics_seed(1, 2, 0, 1, 0));
        assert!(!is_eligible_analytics_seed(5, 0, 1, 0, -1));
    }
}
