use std::collections::HashSet;

pub fn extract_spotify_raw_id(id: &str) -> String {
    let trimmed = id.trim();
    trimmed
        .strip_prefix("app.moosync.spotify:")
        .or_else(|| trimmed.strip_prefix("spotify:track:"))
        .or_else(|| trimmed.strip_prefix("spotify:artist:"))
        .or_else(|| trimmed.strip_prefix("spotify:album:"))
        .or_else(|| trimmed.strip_prefix("spotify:playlist:"))
        .or_else(|| trimmed.strip_prefix("spotify:"))
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}

pub fn format_song_identity_key(title: Option<&str>, artist: Option<&str>) -> String {
    let title = title.unwrap_or("").trim().to_lowercase();
    let artist = artist.unwrap_or("").trim().to_lowercase();
    format!("{title}|{artist}")
}

pub fn history_fingerprint_from_pieces<'a>(pieces: impl Iterator<Item = &'a str>) -> String {
    pieces.take(15).collect::<Vec<_>>().join(",")
}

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
