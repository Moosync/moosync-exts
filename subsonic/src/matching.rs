//! Pure string normalization, exact song matching, and pagination helpers.

pub const VIRTUAL_PREFIX: &str = "__virtual__:";
pub const VIRTUAL_ALL_SONGS: &str = "__virtual__:all_songs";
pub const VIRTUAL_STARRED: &str = "__virtual__:starred";
pub const VIRTUAL_NEWEST: &str = "__virtual__:newest";
pub const VIRTUAL_FREQUENT: &str = "__virtual__:frequent";
pub const VIRTUAL_RECENT: &str = "__virtual__:recent";
pub const VIRTUAL_HIGHEST: &str = "__virtual__:highest";
pub const VIRTUAL_RANDOM: &str = "__virtual__:random";

pub const PACKAGE_NAME: &str = "app.moosync.subsonic";
pub const EXT_URL_PREFIX: &str = "extension://app.moosync.subsonic/";
pub const EXT_COVER_URL_PREFIX: &str = "extension://app.moosync.subsonic/cover/";
pub const DURATION_TOLERANCE_SECS: i64 = 5;

pub fn strip_package_prefix(id: &str) -> &str {
    let trimmed = id.trim();
    if let Some(rest) = trimmed.strip_prefix(EXT_COVER_URL_PREFIX) {
        return rest;
    }
    if let Some(rest) = trimmed.strip_prefix(EXT_URL_PREFIX) {
        return rest;
    }
    if let Some(rest) = trimmed.strip_prefix("app.moosync.subsonic:") {
        return rest;
    }
    trimmed
}

pub fn is_subsonic_identifier(value: &str) -> bool {
    value.starts_with("app.moosync.subsonic:") || value.starts_with(EXT_URL_PREFIX)
}

pub fn normalize_server_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some(stripped) = trimmed.strip_suffix("/rest") {
        stripped.trim_end_matches('/').to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn normalize_text(raw: &str) -> String {
    raw.split_whitespace()
        .map(|part| part.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Checks whether a candidate Subsonic track is an exact match for a queried track.
///
/// Requires exact normalized title match. When the query provides artist names, at least one
/// must match the candidate's artist string or OpenSubsonic artist list (exact normalized).
/// When both durations are positive, rejects candidates differing by more than
/// `DURATION_TOLERANCE_SECS`.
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

    let norm_query_artists: Vec<String> = query_artists
        .iter()
        .map(|artist| normalize_text(artist))
        .filter(|artist| !artist.is_empty())
        .collect();

    if !norm_query_artists.is_empty() {
        let mut norm_cand_artists: Vec<String> = candidate_artists
            .iter()
            .map(|artist| normalize_text(artist))
            .filter(|artist| !artist.is_empty())
            .collect();
        if let Some(single) = candidate_artist {
            let norm_single = normalize_text(single);
            if !norm_single.is_empty() {
                norm_cand_artists.push(norm_single.clone());
                for part in split_artist_names(&norm_single) {
                    norm_cand_artists.push(part);
                }
            }
        }
        let artist_matches = norm_query_artists
            .iter()
            .any(|qa| norm_cand_artists.iter().any(|ca| ca == qa));
        if !artist_matches {
            return false;
        }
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

fn split_artist_names(normalized: &str) -> Vec<String> {
    normalized
        .split([',', ';', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

pub fn parse_offset_token(token: Option<&str>) -> usize {
    token
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(0)
}

pub fn next_offset_token(offset: usize, returned_count: usize, page_size: usize) -> Option<String> {
    if page_size > 0 && returned_count >= page_size {
        Some((offset + returned_count).to_string())
    } else {
        None
    }
}

pub fn build_stream_cache_key(song_id: &str, format: Option<&str>, max_bitrate: Option<u32>) -> String {
    let fmt = format
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("raw");
    let br = max_bitrate.unwrap_or(0);
    format!("subsonic:{song_id}:{fmt}:{br}")
}

pub fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_prefix_handles_all_formats() {
        assert_eq!(strip_package_prefix("app.moosync.subsonic:abc-123"), "abc-123");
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
}
