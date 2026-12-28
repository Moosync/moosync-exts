//! Track matching and ID encoding/decoding helpers for Bandcamp.

pub const PACKAGE_NAME: &str = "app.moosync.bandcamp";
pub const PACKAGE_PREFIX: &str = "app.moosync.bandcamp:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackRef {
    pub band_id: u64,
    pub tralbum_type: char,
    pub tralbum_id: u64,
    pub track_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumRef {
    pub band_id: u64,
    pub album_id: u64,
}

pub fn strip_package_prefix(raw: &str) -> &str {
    raw.trim()
        .strip_prefix(PACKAGE_PREFIX)
        .unwrap_or_else(|| raw.trim())
}

pub fn format_track_id(band_id: u64, tralbum_type: char, tralbum_id: u64, track_id: u64) -> String {
    format!("track:{band_id}:{tralbum_type}:{tralbum_id}:{track_id}")
}

pub fn parse_track_id(raw: &str) -> Option<TrackRef> {
    let cleaned = strip_package_prefix(raw);
    let mut parts = cleaned.split(':');
    if parts.next()? != "track" {
        return None;
    }
    let band_id = parts.next()?.parse::<u64>().ok()?;
    let type_str = parts.next()?;
    let tralbum_type = match type_str {
        "a" => 'a',
        "t" => 't',
        _ => return None,
    };
    let tralbum_id = parts.next()?.parse::<u64>().ok()?;
    let track_id = parts.next()?.parse::<u64>().ok()?;
    Some(TrackRef {
        band_id,
        tralbum_type,
        tralbum_id,
        track_id,
    })
}

pub fn format_album_id(band_id: u64, album_id: u64) -> String {
    format!("album:{band_id}:{album_id}")
}

pub fn parse_album_id(raw: &str) -> Option<AlbumRef> {
    let cleaned = strip_package_prefix(raw);
    let mut parts = cleaned.split(':');
    if parts.next()? != "album" {
        return None;
    }
    let band_id = parts.next()?.parse::<u64>().ok()?;
    let album_id = parts.next()?.parse::<u64>().ok()?;
    Some(AlbumRef { band_id, album_id })
}

pub fn format_artist_id(band_id: u64) -> String {
    format!("artist:{band_id}")
}

pub fn parse_artist_id(raw: &str) -> Option<u64> {
    let cleaned = strip_package_prefix(raw);
    let rest = cleaned.strip_prefix("artist:")?;
    rest.parse::<u64>().ok()
}

pub fn normalize_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchCandidate {
    pub id: String,
    pub title: String,
    pub artist: String,
}

/// Picks the best matching Bandcamp candidate by normalized title and artist similarity.
pub fn select_best_match(
    query_title: &str,
    query_artist: &str,
    candidates: &[MatchCandidate],
) -> Option<String> {
    let norm_title = normalize_text(query_title);
    if norm_title.is_empty() {
        return None;
    }
    let norm_artist = normalize_text(query_artist);
    let mut best: Option<(i32, &str)> = None;

    for candidate in candidates {
        let cand_title = normalize_text(&candidate.title);
        let cand_artist = normalize_text(&candidate.artist);
        let mut score = if cand_title == norm_title {
            100
        } else if cand_title.contains(&norm_title) || norm_title.contains(&cand_title) {
            50
        } else {
            0
        };
        if score == 0 {
            continue;
        }
        if !norm_artist.is_empty() {
            if cand_artist == norm_artist {
                score += 80;
            } else if cand_artist.contains(&norm_artist) || norm_artist.contains(&cand_artist) {
                score += 40;
            } else {
                continue;
            }
        }
        if best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, candidate.id.as_str()));
        }
    }

    best.map(|(_, id)| id.to_string())
}
