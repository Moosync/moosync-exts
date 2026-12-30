//! Pure helpers for Apple Music recommendation ID validation, unpacking, and deduplication.

use std::collections::{HashSet, VecDeque};

use serde_json::Value as JsonValue;

/// Default recommendation response limit when unspecified or zero.
pub const DEFAULT_RECOMMENDATIONS_LIMIT: usize = 30;
/// Maximum recommendation response limit allowed per request.
pub const MAX_RECOMMENDATIONS_LIMIT: usize = 50;
/// Apple Music extension package identifier used for ownership checks.
pub const EXTENSION_PACKAGE_NAME: &str = "app.moosync.apple.music";
const PACKAGE_PREFIX: &str = "app.moosync.apple.music:";
const APPLE_MUSIC_PREFIX: &str = "applemusic:";

/// Nested catalog or library resource referenced in personal recommendations or heavy rotation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PersonalRecResourceRef {
    Playlist(String),
    Album(String),
    LibraryAlbum(String),
    Station(String),
}

/// Resolves the requested recommendation limit, defaulting to 30 and clamping to `[1, 50]`.
pub fn resolve_recommendation_limit(limit: Option<u32>) -> usize {
    match limit {
        Some(value) if value > 0 => (value as usize).clamp(1, MAX_RECOMMENDATIONS_LIMIT),
        _ => DEFAULT_RECOMMENDATIONS_LIMIT,
    }
}

/// Returns `true` when `value` is a non-empty ASCII numeric Apple Music catalog ID.
pub fn is_catalog_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

/// Strips Apple Music package and URI prefixes from a song ID for exclusion matching.
pub fn extract_apple_music_raw_id(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_pkg = trimmed.strip_prefix(PACKAGE_PREFIX).unwrap_or(trimmed);
    without_pkg
        .strip_prefix(APPLE_MUSIC_PREFIX)
        .unwrap_or(without_pkg)
        .trim()
        .to_string()
}

/// Extracts a catalog artist ID only when ownership is explicitly Apple Music.
pub fn extract_owned_catalog_artist_id(id: Option<&str>, extension: Option<&str>) -> Option<String> {
    let raw = id.map(str::trim).filter(|s| !s.is_empty())?;
    let is_prefixed = raw.starts_with(PACKAGE_PREFIX) || raw.starts_with(APPLE_MUSIC_PREFIX);
    if is_prefixed {
        let without_pkg = raw.strip_prefix(PACKAGE_PREFIX).unwrap_or(raw);
        let without_am = without_pkg
            .strip_prefix(APPLE_MUSIC_PREFIX)
            .unwrap_or(without_pkg);
        let stripped = without_am.strip_prefix("artist:").unwrap_or(without_am).trim();
        return is_catalog_digits(stripped).then(|| stripped.to_string());
    }
    if extension == Some(EXTENSION_PACKAGE_NAME) {
        let stripped = raw.strip_prefix("artist:").unwrap_or(raw).trim();
        return is_catalog_digits(stripped).then(|| stripped.to_string());
    }
    None
}

/// Extracts catalog artist IDs from `/v1/catalog/{sf}/songs/{id}?include=artists` JSON.
pub fn extract_song_artist_ids(json: &JsonValue) -> Vec<String> {
    let mut ids = Vec::new();
    let Some(artists) = json
        .pointer("/data/0/relationships/artists/data")
        .and_then(JsonValue::as_array)
    else {
        return ids;
    };
    for artist in artists {
        if let Some(id) = artist.get("id").and_then(JsonValue::as_str).map(str::trim)
            && is_catalog_digits(id)
        {
            ids.push(id.to_string());
        }
    }
    ids
}

/// Extracts up to `max` catalog artist IDs from a `data` array response (e.g. `similar-artists`).
pub fn extract_artist_ids_from_data(json: &JsonValue, max: usize) -> Vec<String> {
    let mut ids = Vec::new();
    let Some(items) = json.get("data").and_then(JsonValue::as_array) else {
        return ids;
    };
    for item in items {
        if ids.len() >= max {
            break;
        }
        if let Some(id) = item.get("id").and_then(JsonValue::as_str).map(str::trim)
            && is_catalog_digits(id)
        {
            ids.push(id.to_string());
        }
    }
    ids
}

/// Unpacks embedded songs and bounded playlist/album/station refs from personal recommendation JSON.
pub fn extract_personal_recommendation_refs(
    json: &JsonValue,
    max_refs: usize,
) -> (Vec<JsonValue>, Vec<PersonalRecResourceRef>) {
    let mut direct_songs = Vec::new();
    let mut refs = Vec::new();
    let mut seen_refs = HashSet::new();

    let Some(data) = json.get("data").and_then(JsonValue::as_array) else {
        return (direct_songs, refs);
    };

    for entry in data {
        if let Some(contents) = entry
            .pointer("/relationships/contents/data")
            .and_then(JsonValue::as_array)
        {
            for item in contents {
                collect_personal_item(item, max_refs, &mut direct_songs, &mut refs, &mut seen_refs);
            }
        } else {
            collect_personal_item(entry, max_refs, &mut direct_songs, &mut refs, &mut seen_refs);
        }
    }

    (direct_songs, refs)
}

/// Classifies a single personal recommendation node into direct songs or bounded resource refs.
fn collect_personal_item(
    item: &JsonValue,
    max_refs: usize,
    direct_songs: &mut Vec<JsonValue>,
    refs: &mut Vec<PersonalRecResourceRef>,
    seen_refs: &mut HashSet<PersonalRecResourceRef>,
) {
    let item_type = item.get("type").and_then(JsonValue::as_str).unwrap_or("");
    let id = item
        .get("id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .unwrap_or("");

    if matches!(item_type, "songs" | "library-songs") {
        direct_songs.push(item.clone());
        return;
    }

    if let Some(tracks) = item
        .pointer("/relationships/tracks/data")
        .and_then(JsonValue::as_array)
    {
        for track in tracks {
            direct_songs.push(track.clone());
        }
        if !tracks.is_empty() {
            return;
        }
    }

    if id.is_empty() || refs.len() >= max_refs {
        return;
    }
    let resource_ref = match item_type {
        "playlists" | "library-playlists" => Some(PersonalRecResourceRef::Playlist(id.to_string())),
        "albums" => is_catalog_digits(id).then(|| PersonalRecResourceRef::Album(id.to_string())),
        "library-albums" => Some(PersonalRecResourceRef::LibraryAlbum(id.to_string())),
        "stations" => Some(PersonalRecResourceRef::Station(id.to_string())),
        _ => None,
    };
    if let Some(r) = resource_ref
        && seen_refs.insert(r.clone())
    {
        refs.push(r);
    }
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

/// Interleaves multiple seed track lists round-robin so no single artist dominates results.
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
    use serde_json::json;

    use super::*;

    #[test]
    fn enforces_strict_apple_music_artist_id_ownership() {
        assert_eq!(
            extract_owned_catalog_artist_id(
                Some("app.moosync.apple.music:applemusic:artist:32940"),
                None
            ),
            Some("32940".to_string())
        );
        assert_eq!(
            extract_owned_catalog_artist_id(Some("applemusic:artist:32940"), None),
            Some("32940".to_string())
        );
        assert_eq!(
            extract_owned_catalog_artist_id(Some("32940"), Some(EXTENSION_PACKAGE_NAME)),
            Some("32940".to_string())
        );
        assert_eq!(
            extract_owned_catalog_artist_id(Some("32940"), Some("app.moosync.tidal")),
            None
        );
        assert_eq!(extract_owned_catalog_artist_id(Some("32940"), None), None);
    }

    #[test]
    fn unpacks_personal_recommendations_and_heavy_rotation() {
        let payload = json!({
            "data": [
                {
                    "id": "rec-1",
                    "type": "personal-recommendation",
                    "relationships": {
                        "contents": {
                            "data": [
                                {"id": "pl.abc123", "type": "playlists"},
                                {"id": "269572838", "type": "albums"},
                                {"id": "l.heavy99", "type": "library-albums"},
                                {"id": "ra.987", "type": "stations"},
                                {
                                    "id": "269573364",
                                    "type": "songs",
                                    "attributes": {"name": "Billie Jean"}
                                }
                            ]
                        }
                    }
                }
            ]
        });
        let (songs, refs) = extract_personal_recommendation_refs(&payload, 4);
        assert_eq!(songs.len(), 1);
        assert_eq!(
            refs,
            vec![
                PersonalRecResourceRef::Playlist("pl.abc123".to_string()),
                PersonalRecResourceRef::Album("269572838".to_string()),
                PersonalRecResourceRef::LibraryAlbum("l.heavy99".to_string()),
                PersonalRecResourceRef::Station("ra.987".to_string()),
            ]
        );
    }

    #[test]
    fn fingerprints_non_empty_id_or_title_fallback() {
        assert_eq!(
            history_fingerprint_piece(Some("   "), Some("Billie Jean")),
            "Billie Jean"
        );
        assert_eq!(
            history_fingerprint_piece(Some("applemusic:1"), Some("Billie Jean")),
            "applemusic:1"
        );
        assert_eq!(history_fingerprint_piece(Some(""), None), "");
    }

    #[test]
    fn normalizes_limits_keys_and_deduplicates() {
        assert_eq!(resolve_recommendation_limit(None), 30);
        assert_eq!(resolve_recommendation_limit(Some(0)), 30);
        assert_eq!(resolve_recommendation_limit(Some(18)), 18);
        assert_eq!(resolve_recommendation_limit(Some(99)), 50);

        assert_eq!(
            extract_apple_music_raw_id("app.moosync.apple.music:applemusic:269573364"),
            "269573364"
        );
        assert_eq!(
            normalize_identity_key("  Billie   Jean | Michael\tJackson "),
            Some("billie jean|michael jackson".to_string())
        );
        assert_eq!(normalize_identity_key("|"), None);

        assert!(is_eligible_analytics_seed(0, 0, 1, 0, 0));
        assert!(!is_eligible_analytics_seed(8, 0, 1, 1, -1));

        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        assert!(accept_unique_recommendation(
            "1",
            "t1|a1",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "1",
            "t2|a2",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "2",
            "t1|a1",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "3",
            "t3|a3",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "4",
            "t4|a4",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }

    #[test]
    fn interleaves_groups_and_lists() {
        assert_eq!(
            interleave_groups(vec![vec![1, 2], vec![10, 20]]),
            vec![1, 10, 2, 20]
        );
        assert_eq!(interleave_lists(vec![1, 3], vec![2, 4, 6]), vec![1, 2, 3, 4, 6]);
    }
}
