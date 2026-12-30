//! Pure helpers for Last.fm recommendation IDs, cover filtering, and deduplication.

use std::collections::{HashSet, VecDeque};

/// Default recommendation response limit when unspecified or zero.
pub const DEFAULT_RECOMMENDATIONS_LIMIT: usize = 30;
/// Maximum recommendation response limit allowed per request.
pub const MAX_RECOMMENDATIONS_LIMIT: usize = 50;
/// MD5 hash identifying Last.fm's generic star placeholder artwork.
pub const LASTFM_PLACEHOLDER_COVER_HASH: &str = "2a96cbd8b46e442fc41c2b86b821562f";

/// Resolves the requested recommendation limit, defaulting to 30 and clamping to `[1, 50]`.
pub fn resolve_recommendation_limit(limit: Option<u32>) -> usize {
    match limit {
        Some(value) if value > 0 => (value as usize).clamp(1, MAX_RECOMMENDATIONS_LIMIT),
        _ => DEFAULT_RECOMMENDATIONS_LIMIT,
    }
}

/// Strips the Last.fm package prefix from a song ID for exclusion matching.
pub fn normalize_lastfm_song_id(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix("app.moosync.lastfm:")
        .unwrap_or(trimmed)
        .trim()
        .to_string()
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

/// Synthesizes a deterministic non-empty song ID from `mbid` or normalized `artist::title`.
pub fn synthesize_song_id(mbid: Option<&str>, artist: &str, title: &str) -> String {
    if let Some(clean_mbid) = mbid.map(str::trim).filter(|s| !s.is_empty()) {
        return clean_mbid.to_string();
    }
    let artist_slug = slugify_segment(artist);
    let title_slug = slugify_segment(title);
    match (artist_slug.is_empty(), title_slug.is_empty()) {
        (false, false) => format!("{artist_slug}::{title_slug}"),
        (false, true) => artist_slug,
        (true, false) => title_slug,
        (true, true) => "unknown::track".to_string(),
    }
}

/// Converts free-form metadata text into a lowercase hyphen-separated identifier segment.
fn slugify_segment(raw: &str) -> String {
    let mut slug = String::with_capacity(raw.len());
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                slug.push(lower);
            }
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// Returns `true` when `url` is empty or points to Last.fm's placeholder star artwork.
pub fn is_placeholder_cover(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.is_empty() || trimmed.contains(LASTFM_PLACEHOLDER_COVER_HASH)
}

/// Selects the highest-resolution non-placeholder cover URL from `(size, url)` pairs.
pub fn select_best_cover_url<'a>(images: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<String> {
    let mut best: Option<(u8, String)> = None;
    for (size, url) in images {
        if is_placeholder_cover(url) {
            continue;
        }
        let rank = match size.trim().to_ascii_lowercase().as_str() {
            "mega" => 5,
            "extralarge" => 4,
            "large" => 3,
            "medium" => 2,
            "small" => 1,
            _ => 0,
        };
        if best.as_ref().is_none_or(|(best_rank, _)| rank > *best_rank) {
            best = Some((rank, url.trim().to_string()));
        }
    }
    best.map(|(_, url)| url)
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
    fn synthesizes_mbid_or_slug_song_ids() {
        assert_eq!(
            synthesize_song_id(Some("  abc-123  "), "Daft Punk", "One More Time"),
            "abc-123"
        );
        assert_eq!(
            synthesize_song_id(Some(""), "Daft Punk", "One More Time!"),
            "daft-punk::one-more-time"
        );
        assert_eq!(
            synthesize_song_id(None, "  AC/DC  ", "Back   In Black"),
            "ac-dc::back-in-black"
        );
        assert_eq!(synthesize_song_id(None, "", ""), "unknown::track");
    }

    #[test]
    fn strips_lastfm_placeholder_cover_art() {
        let placeholder =
            "https://lastfm.freetls.fastly.net/i/u/300x300/2a96cbd8b46e442fc41c2b86b821562f.png";
        let real = "https://lastfm.freetls.fastly.net/i/u/300x300/realhash123.png";

        assert!(is_placeholder_cover(placeholder));
        assert!(is_placeholder_cover("   "));
        assert!(!is_placeholder_cover(real));

        assert_eq!(
            select_best_cover_url([("extralarge", placeholder), ("large", placeholder)]),
            None
        );
        assert_eq!(
            select_best_cover_url([("medium", real), ("extralarge", placeholder)]),
            Some(real.to_string())
        );
        assert_eq!(
            select_best_cover_url([
                ("medium", "https://img/med.jpg"),
                ("extralarge", "https://img/xl.jpg"),
            ]),
            Some("https://img/xl.jpg".to_string())
        );
    }

    #[test]
    fn normalizes_limits_ids_keys_and_dedup() {
        assert_eq!(resolve_recommendation_limit(None), 30);
        assert_eq!(resolve_recommendation_limit(Some(0)), 30);
        assert_eq!(resolve_recommendation_limit(Some(12)), 12);
        assert_eq!(resolve_recommendation_limit(Some(99)), 50);

        assert_eq!(
            normalize_lastfm_song_id("app.moosync.lastfm:daft-punk::around-the-world"),
            "daft-punk::around-the-world"
        );
        assert_eq!(
            normalize_identity_key("  Harder   Better | Daft\tPunk "),
            Some("harder better|daft punk".to_string())
        );
        assert_eq!(normalize_identity_key(" | "), None);

        assert!(is_eligible_analytics_seed(0, 0, 1, 0, 0));
        assert!(is_eligible_analytics_seed(2, 1, 0, 0, 0));
        assert!(!is_eligible_analytics_seed(5, 0, 1, 1, -1));

        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        assert!(accept_unique_recommendation(
            "id1",
            "t1|a1",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id1",
            "t2|a2",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id2",
            "t1|a1",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "id3",
            "t3|a3",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id4",
            "t4|a4",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }

    #[test]
    fn interleaves_and_fingerprints_deterministically() {
        assert_eq!(interleave_lists(vec![1, 3, 5], vec![2, 4]), vec![1, 2, 3, 4, 5]);
        assert_eq!(
            interleave_groups(vec![vec![1, 2], vec![10, 20, 30], vec![100]]),
            vec![1, 10, 100, 2, 20, 30]
        );
        assert_eq!(
            history_fingerprint_piece(Some(""), Some("Veridis Quo")),
            "Veridis Quo"
        );
        assert_eq!(
            history_fingerprint_piece(Some("   "), Some("  Veridis Quo ")),
            "Veridis Quo"
        );
        assert_eq!(
            history_fingerprint_piece(Some(" mbid-1 "), Some("Veridis Quo")),
            "mbid-1"
        );
        assert_eq!(history_fingerprint_piece(Some("   "), Some("   ")), "");
        assert_eq!(history_fingerprint_piece(None, None), "");
        let pieces: Vec<String> = (0..20).map(|i| format!("s{i}")).collect();
        let fp = history_fingerprint_from_pieces(pieces.iter().map(String::as_str));
        assert_eq!(fp.split(',').count(), 15);
    }
}
