//! Bandcamp URL classification and parsing helpers.

use url::Url;

const BANDCAMP_DOMAIN: &str = "bandcamp.com";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BandcampQuery {
    TrackUrl(String),
    AlbumUrl(String),
    ArtistUrl(String),
    FanUrl(String),
    ForeignUrl,
    SearchTerm,
}

fn is_bandcamp_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == BANDCAMP_DOMAIN || lower.ends_with(".bandcamp.com")
}

/// Classifies a user search query into a Bandcamp URL target, foreign URL, or free-text search.
pub fn classify_query(raw: &str) -> BandcampQuery {
    let trimmed = raw.trim();
    let Ok(parsed) = Url::parse(trimmed) else {
        return BandcampQuery::SearchTerm;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return BandcampQuery::SearchTerm;
    }
    let Some(host) = parsed.host_str() else {
        return BandcampQuery::ForeignUrl;
    };
    if !is_bandcamp_host(host) {
        return BandcampQuery::ForeignUrl;
    }

    let lower_host = host.to_ascii_lowercase();
    let path_segments: Vec<&str> = parsed
        .path_segments()
        .map(|segs| segs.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();

    let canonical = {
        let mut clean = parsed.clone();
        clean.set_fragment(None);
        clean.set_query(None);
        clean.to_string()
    };

    if lower_host == BANDCAMP_DOMAIN || lower_host == "www.bandcamp.com" {
        if let Some(first) = path_segments.first() {
            if matches!(
                *first,
                "discover" | "tag" | "search" | "login" | "api" | "cart" | "settings"
            ) {
                return BandcampQuery::ForeignUrl;
            }
            return BandcampQuery::FanUrl(canonical);
        }
        return BandcampQuery::ForeignUrl;
    }

    match path_segments.as_slice() {
        ["track", _slug, ..] => BandcampQuery::TrackUrl(canonical),
        ["album", _slug, ..] => BandcampQuery::AlbumUrl(canonical),
        [] | ["music"] | ["releases"] => BandcampQuery::ArtistUrl(canonical),
        _ => BandcampQuery::ArtistUrl(canonical),
    }
}

/// Extracts an `identity` cookie value from either a raw cookie value or full `Cookie` header.
pub fn extract_identity_cookie(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    for part in trimmed.split(';') {
        let piece = part.trim();
        if let Some((name, value)) = piece.split_once('=') {
            if name.trim().eq_ignore_ascii_case("identity") {
                let cleaned = value.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    if !trimmed.contains('=') && !trimmed.contains(';') && !trimmed.contains(' ') {
        return Some(trimmed.trim_matches('"').to_string());
    }
    None
}
