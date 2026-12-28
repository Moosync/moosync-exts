//! TIDAL URL parsing and classification helpers.

use url::Url;

const TIDAL_HOSTS: &[&str] = &["tidal.com", "www.tidal.com", "listen.tidal.com"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TidalTarget {
    Track(u64),
    Album(u64),
    Artist(u64),
    Playlist(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TidalQuery {
    Target(TidalTarget),
    ForeignUrl,
    SearchTerm,
}

fn is_tidal_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    TIDAL_HOSTS.iter().any(|allowed| *allowed == lower)
}

/// Classifies a query into a TIDAL entity target, foreign URL, or free-text search term.
pub fn classify_query(raw: &str) -> TidalQuery {
    let trimmed = raw.trim();
    let Ok(parsed) = Url::parse(trimmed) else {
        return TidalQuery::SearchTerm;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return TidalQuery::SearchTerm;
    }
    let Some(host) = parsed.host_str() else {
        return TidalQuery::ForeignUrl;
    };
    if !is_tidal_host(host) {
        return TidalQuery::ForeignUrl;
    }

    let mut segments: Vec<&str> = parsed
        .path_segments()
        .map(|segs| segs.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    if segments.first() == Some(&"browse") {
        segments.remove(0);
    }

    match segments.as_slice() {
        ["track", id_str, ..] => match id_str.parse::<u64>() {
            Ok(id) => TidalQuery::Target(TidalTarget::Track(id)),
            Err(_) => TidalQuery::ForeignUrl,
        },
        ["album", id_str, ..] => match id_str.parse::<u64>() {
            Ok(id) => TidalQuery::Target(TidalTarget::Album(id)),
            Err(_) => TidalQuery::ForeignUrl,
        },
        ["artist", id_str, ..] => match id_str.parse::<u64>() {
            Ok(id) => TidalQuery::Target(TidalTarget::Artist(id)),
            Err(_) => TidalQuery::ForeignUrl,
        },
        ["playlist", uuid, ..] if !uuid.is_empty() => {
            TidalQuery::Target(TidalTarget::Playlist((*uuid).to_string()))
        }
        _ => TidalQuery::ForeignUrl,
    }
}
