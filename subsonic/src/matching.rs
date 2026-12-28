//! Pure string normalization, exact track matching, hashing, and pagination helpers.

pub const VIRTUAL_PREFIX: &str = "__virtual__:";
pub const VIRTUAL_ALL_SONGS: &str = "__virtual__:all_songs";
pub const VIRTUAL_STARRED: &str = "__virtual__:starred";
pub const VIRTUAL_NEWEST: &str = "__virtual__:newest";
pub const VIRTUAL_FREQUENT: &str = "__virtual__:frequent";
pub const VIRTUAL_RECENT: &str = "__virtual__:recent";
pub const VIRTUAL_HIGHEST: &str = "__virtual__:highest";
pub const VIRTUAL_RANDOM: &str = "__virtual__:random";

pub const PACKAGE_NAME: &str = "app.moosync.subsonic";
pub const PACKAGE_PREFIX: &str = "app.moosync.subsonic:";
pub const EXT_ACTION_PREFIX: &str = "extension:app.moosync.subsonic:";
pub const EXT_URL_PREFIX: &str = "extension://app.moosync.subsonic/";
pub const EXT_COVER_URL_PREFIX: &str = "extension://app.moosync.subsonic/cover/";
pub const DURATION_TOLERANCE_SECS: i64 = 5;

const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

/// Strips any Moosync Subsonic package, URL, or action prefix from `id`.
pub fn strip_package_prefix(id: &str) -> &str {
    let trimmed = id.trim();
    for prefix in [
        EXT_COVER_URL_PREFIX,
        EXT_URL_PREFIX,
        EXT_ACTION_PREFIX,
        PACKAGE_PREFIX,
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest;
        }
    }
    trimmed
}

/// Returns `true` if `value` carries a Subsonic package or extension URL prefix.
pub fn is_subsonic_identifier(value: &str) -> bool {
    value.starts_with(PACKAGE_PREFIX)
        || value.starts_with(EXT_URL_PREFIX)
        || value.starts_with(EXT_ACTION_PREFIX)
}

/// Extracts a raw Subsonic entity ID when `id` is prefixed or `extension` matches this package.
///
/// # Examples
/// ```ignore
/// assert_eq!(extract_subsonic_entity_id(Some("app.moosync.subsonic:42"), None), Some("42"));
/// assert_eq!(extract_subsonic_entity_id(Some("42"), Some("app.moosync.subsonic")), Some("42"));
/// assert_eq!(extract_subsonic_entity_id(Some("42"), Some("other")), None);
/// ```
pub fn extract_subsonic_entity_id<'a>(
    id: Option<&'a str>,
    extension: Option<&str>,
) -> Option<&'a str> {
    let raw = id.filter(|value| !value.trim().is_empty())?;
    if is_subsonic_identifier(raw) || extension == Some(PACKAGE_NAME) {
        return Some(strip_package_prefix(raw));
    }
    None
}

/// Normalizes a Subsonic server URL by trimming whitespace, trailing slashes, and `/rest`.
pub fn normalize_server_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some(stripped) = trimmed.strip_suffix("/rest") {
        stripped.trim_end_matches('/').to_string()
    } else {
        trimmed.to_string()
    }
}

/// Lowercases `raw` and collapses consecutive whitespace into single spaces.
pub fn normalize_text(raw: &str) -> String {
    raw.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns `true` when a candidate matches normalized title, artist (if given), and duration (±5 s).
///
/// # Examples
/// ```ignore
/// assert!(is_exact_track_match("Hello", &["Adele"], Some(295), "hello", Some("Adele"), &[], Some(296)));
/// ```
pub fn is_exact_track_match(
    query_title: &str,
    query_artists: &[&str],
    query_duration_secs: Option<i64>,
    candidate_title: &str,
    candidate_artist: Option<&str>,
    candidate_artists: &[&str],
    candidate_duration_secs: Option<i64>,
) -> bool {
    let norm_query_title = normalize_text(query_title);
    let norm_cand_title = normalize_text(candidate_title);
    if norm_query_title.is_empty() || norm_query_title != norm_cand_title {
        return false;
    }

    if !artists_match(query_artists, candidate_artist, candidate_artists) {
        return false;
    }

    if let (Some(qd), Some(cd)) = (query_duration_secs, candidate_duration_secs)
        && qd > 0
        && cd > 0
        && (qd - cd).abs() > DURATION_TOLERANCE_SECS
    {
        return false;
    }

    true
}

/// Checks whether at least one queried artist matches the candidate's single or multi-artist list.
fn artists_match(
    query_artists: &[&str],
    candidate_artist: Option<&str>,
    candidate_artists: &[&str],
) -> bool {
    let norm_query: Vec<String> = query_artists
        .iter()
        .map(|artist| normalize_text(artist))
        .filter(|artist| !artist.is_empty())
        .collect();
    if norm_query.is_empty() {
        return true;
    }

    let mut norm_cand: Vec<String> = candidate_artists
        .iter()
        .map(|artist| normalize_text(artist))
        .filter(|artist| !artist.is_empty())
        .collect();
    if let Some(single) = candidate_artist {
        let norm_single = normalize_text(single);
        if !norm_single.is_empty() {
            norm_cand.extend(split_artist_names(&norm_single));
            norm_cand.push(norm_single);
        }
    }

    norm_query
        .iter()
        .any(|qa| norm_cand.iter().any(|ca| ca == qa))
}

/// Splits a normalized artist string on common multi-artist delimiters.
fn split_artist_names(normalized: &str) -> Vec<String> {
    normalized
        .split([',', ';', '/'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Parses a pagination offset token, defaulting to `0` when absent or invalid.
pub fn parse_offset_token(token: Option<&str>) -> usize {
    token
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(0)
}

/// Returns the next offset token when a full page of items was retrieved.
///
/// # Examples
/// ```ignore
/// assert_eq!(next_offset_token(0, 10, 10), Some("10".into()));
/// assert_eq!(next_offset_token(10, 4, 10), None);
/// ```
pub fn next_offset_token(offset: usize, returned_count: usize, page_size: usize) -> Option<String> {
    if page_size > 0 && returned_count >= page_size {
        Some((offset + returned_count).to_string())
    } else {
        None
    }
}

/// Returns the next offset token when `offset + returned_count < total`.
pub fn next_slice_token(offset: usize, returned_count: usize, total: usize) -> Option<String> {
    let next = offset + returned_count;
    (returned_count > 0 && next < total).then(|| next.to_string())
}

/// Slices a page out of `items` and returns the next offset token if more items remain.
pub fn paginate_slice<T>(
    mut items: Vec<T>,
    offset: usize,
    page_size: usize,
) -> (Vec<T>, Option<String>) {
    let total = items.len();
    if page_size == 0 || offset >= total {
        return (Vec::new(), None);
    }
    let end = (offset + page_size).min(total);
    let page: Vec<T> = items.drain(offset..end).collect();
    let next = next_slice_token(offset, page.len(), total);
    (page, next)
}

/// Builds a deterministic audio-cache key independent of per-request Subsonic auth salts.
pub fn build_stream_cache_key(
    song_id: &str,
    format: Option<&str>,
    max_bitrate: Option<u32>,
) -> String {
    let fmt = format
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("raw");
    let br = max_bitrate.unwrap_or(0);
    format!("subsonic:{song_id}:{fmt}:{br}")
}

/// Computes a 64-bit FNV-1a hex digest for non-cryptographic cache namespacing.
pub fn fnv1a_hex(input: &str) -> String {
    format!("{:016x}", fnv1a_update(FNV_OFFSET_BASIS, input))
}

/// Computes a stable FNV-1a hex fingerprint across ordered seed identifiers.
pub fn history_fingerprint_from_pieces<'a>(pieces: impl Iterator<Item = &'a str>) -> String {
    let mut hash = FNV_OFFSET_BASIS;
    for piece in pieces {
        hash = fnv1a_update(hash, piece);
        hash ^= u64::from(b'|');
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

/// Feeds the bytes of `input` into a running FNV-1a hash state.
fn fnv1a_update(mut hash: u64, input: &str) -> u64 {
    for byte in input.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_prefix_handles_all_formats() {
        assert_eq!(strip_package_prefix("app.moosync.subsonic:abc-123"), "abc-123");
        assert_eq!(
            strip_package_prefix("extension:app.moosync.subsonic:star:abc-123"),
            "star:abc-123"
        );
        assert_eq!(
            strip_package_prefix("extension://app.moosync.subsonic/abc-123"),
            "abc-123"
        );
        assert_eq!(
            strip_package_prefix("extension://app.moosync.subsonic/cover/cov-1"),
            "cov-1"
        );
        assert_eq!(strip_package_prefix("raw-id"), "raw-id");
    }

    #[test]
    fn extract_subsonic_entity_id_checks_prefix_and_extension() {
        assert_eq!(
            extract_subsonic_entity_id(Some("app.moosync.subsonic:42"), None),
            Some("42")
        );
        assert_eq!(
            extract_subsonic_entity_id(Some("42"), Some(PACKAGE_NAME)),
            Some("42")
        );
        assert_eq!(
            extract_subsonic_entity_id(Some("42"), Some("other.ext")),
            None
        );
        assert_eq!(extract_subsonic_entity_id(Some("  "), Some(PACKAGE_NAME)), None);
    }

    #[test]
    fn normalize_server_url_strips_trailing_slash_and_rest() {
        assert_eq!(
            normalize_server_url("https://music.example.com/"),
            "https://music.example.com"
        );
        assert_eq!(
            normalize_server_url("https://music.example.com/rest/"),
            "https://music.example.com"
        );
        assert_eq!(
            normalize_server_url("  http://localhost:4533/navidrome/rest  "),
            "http://localhost:4533/navidrome"
        );
    }

    #[test]
    fn exact_match_accepts_case_and_whitespace_variants() {
        assert!(is_exact_track_match(
            "  Midnight   City ",
            &["M83"],
            Some(243),
            "midnight city",
            Some("m83"),
            &[],
            Some(245),
        ));
    }

    #[test]
    fn exact_match_accepts_multi_artist_list() {
        assert!(is_exact_track_match(
            "Get Lucky",
            &["Pharrell Williams"],
            Some(248),
            "Get Lucky",
            Some("Daft Punk"),
            &["Daft Punk", "Pharrell Williams"],
            Some(248),
        ));
    }

    #[test]
    fn exact_match_rejects_different_duration_or_artist() {
        assert!(!is_exact_track_match(
            "Midnight City",
            &["M83"],
            Some(243),
            "Midnight City",
            Some("M83"),
            &[],
            Some(300),
        ));
        assert!(!is_exact_track_match(
            "Hello",
            &["Adele"],
            Some(295),
            "Hello",
            Some("Lionel Richie"),
            &[],
            Some(295),
        ));
        assert!(!is_exact_track_match(
            "Track A",
            &["Artist"],
            None,
            "Track A (Remix)",
            Some("Artist"),
            &[],
            None,
        ));
    }

    #[test]
    fn pagination_tokens_compute_next_offset() {
        assert_eq!(parse_offset_token(None), 0);
        assert_eq!(parse_offset_token(Some("20")), 20);
        assert_eq!(parse_offset_token(Some("bad")), 0);
        assert_eq!(next_offset_token(0, 10, 10), Some("10".into()));
        assert_eq!(next_offset_token(10, 4, 10), None);
    }

    #[test]
    fn next_slice_token_handles_exact_boundaries() {
        assert_eq!(next_slice_token(0, 5, 5), None);
        assert_eq!(next_slice_token(0, 5, 6), Some("5".into()));
        assert_eq!(next_slice_token(5, 0, 10), None);
        assert_eq!(next_slice_token(5, 5, 10), None);
    }

    #[test]
    fn paginate_slice_splits_pages_accurately() {
        assert_eq!(paginate_slice::<usize>(vec![], 0, 2), (vec![], None));
        assert_eq!(paginate_slice(vec![1], 0, 2), (vec![1], None));
        assert_eq!(paginate_slice(vec![1, 2], 0, 2), (vec![1, 2], None));

        let items: Vec<usize> = (0..5).collect();
        let (p1, t1) = paginate_slice(items.clone(), 0, 2);
        assert_eq!(p1, vec![0, 1]);
        assert_eq!(t1.as_deref(), Some("2"));

        let (p2, t2) = paginate_slice(items.clone(), 2, 2);
        assert_eq!(p2, vec![2, 3]);
        assert_eq!(t2.as_deref(), Some("4"));

        let (p3, t3) = paginate_slice(items.clone(), 4, 2);
        assert_eq!(p3, vec![4]);
        assert_eq!(t3, None);

        let (oob, t_oob) = paginate_slice(items, 5, 2);
        assert!(oob.is_empty());
        assert_eq!(t_oob, None);
    }

    #[test]
    fn stream_cache_key_is_deterministic() {
        assert_eq!(
            build_stream_cache_key("track-1", Some("opus"), Some(192)),
            "subsonic:track-1:opus:192"
        );
        assert_eq!(
            build_stream_cache_key("track-1", None, None),
            "subsonic:track-1:raw:0"
        );
    }

    #[test]
    fn fingerprint_is_stable_and_sensitive_to_content() {
        let a = history_fingerprint_from_pieces(["s1", "s2"].into_iter());
        let b = history_fingerprint_from_pieces(["s1", "s2"].into_iter());
        let c = history_fingerprint_from_pieces(["s1", "s3"].into_iter());
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
