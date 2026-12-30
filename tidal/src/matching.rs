//! ID formatting, stripping, and fuzzy track matching helpers for TIDAL.

pub const PACKAGE_NAME: &str = "app.moosync.tidal";
pub const PACKAGE_PREFIX: &str = "app.moosync.tidal:";

pub fn strip_package_prefix(raw: &str) -> &str {
    raw.trim()
        .strip_prefix(PACKAGE_PREFIX)
        .unwrap_or_else(|| raw.trim())
}

pub fn format_track_id(id: u64) -> String {
    format!("track:{id}")
}

pub fn parse_track_id(raw: &str) -> Option<u64> {
    let cleaned = strip_package_prefix(raw);
    let stripped = cleaned
        .strip_prefix("track:")
        .or_else(|| cleaned.strip_prefix("tidal:track:"))
        .unwrap_or(cleaned);
    stripped.parse::<u64>().ok()
}

/// Parses a TIDAL track ID only when the song is not owned by a foreign extension.
pub fn parse_native_track_id(raw: &str, extension: Option<&str>) -> Option<u64> {
    let trimmed = raw.trim();
    if let Some(ext) = extension.map(str::trim).filter(|e| !e.is_empty())
        && ext != PACKAGE_NAME
    {
        return None;
    }
    if trimmed.starts_with(PACKAGE_PREFIX)
        || trimmed.starts_with("tidal:track:")
        || trimmed.starts_with("track:")
        || extension.is_some_and(|e| e.trim() == PACKAGE_NAME)
    {
        return parse_track_id(trimmed);
    }
    None
}

pub fn format_album_id(id: u64) -> String {
    format!("album:{id}")
}

pub fn parse_album_id(raw: &str) -> Option<u64> {
    let cleaned = strip_package_prefix(raw);
    let stripped = cleaned.strip_prefix("album:").unwrap_or(cleaned);
    stripped.parse::<u64>().ok()
}

pub fn format_artist_id(id: u64) -> String {
    format!("artist:{id}")
}

pub fn parse_artist_id(raw: &str) -> Option<u64> {
    let cleaned = strip_package_prefix(raw);
    let stripped = cleaned.strip_prefix("artist:").unwrap_or(cleaned);
    stripped.parse::<u64>().ok()
}

pub fn format_playlist_id(uuid: &str) -> String {
    format!("playlist:{uuid}")
}

pub fn parse_playlist_id(raw: &str) -> Option<&str> {
    let cleaned = strip_package_prefix(raw);
    let rest = cleaned.strip_prefix("playlist:").unwrap_or(cleaned);
    if rest.is_empty() {
        return None;
    }
    Some(rest)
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
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<u32>,
}

pub fn select_best_match(
    query_title: &str,
    query_artist: &str,
    query_duration_secs: Option<u32>,
    candidates: &[MatchCandidate],
) -> Option<u64> {
    let norm_title = normalize_text(query_title);
    if norm_title.is_empty() {
        return None;
    }
    let norm_artist = normalize_text(query_artist);
    let mut best: Option<(i32, u64)> = None;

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
        if let (Some(q_dur), Some(c_dur)) = (query_duration_secs, candidate.duration_secs)
            && q_dur > 0
            && c_dur > 0
        {
            let diff = q_dur.abs_diff(c_dur);
            if diff > 90 {
                continue;
            }
            if diff <= 3 {
                score += 30;
            } else if diff <= 10 {
                score += 10;
            }
        }
        if best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, candidate.id));
        }
    }

    best.map(|(_, id)| id)
}
