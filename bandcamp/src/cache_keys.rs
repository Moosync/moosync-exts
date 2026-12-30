//! Cache key builders and TTL constants for Bandcamp.

pub const SEARCH_CACHE_TTL_SECS: u64 = 7200;
pub const LIST_CACHE_TTL_SECS: u64 = 3600;
pub const ARTIST_CACHE_TTL_SECS: u64 = 86400;
/// Cache TTL in seconds for Explore recommendations (1 hour).
pub const RECOMMENDATIONS_EXPLORE_TTL_SECS: u64 = 3600;
/// Cache TTL in seconds for history-seeded recommendations (30 minutes).
pub const RECOMMENDATIONS_HISTORY_TTL_SECS: u64 = 1800;
pub const LYRICS_CACHE_TTL_SECS: u64 = 86400;
pub const COVER_ART_CACHE_TTL_SECS: u64 = 86400;

pub fn search(query: &str) -> String {
    format!("bc:search:{}", query.trim().to_lowercase())
}

pub fn song(id: &str) -> String {
    format!("bc:song:{id}")
}

pub fn album_songs(id: &str, page_token: Option<&str>) -> String {
    match page_token {
        Some(token) if !token.is_empty() => format!("bc:album_songs:{id}:{token}"),
        _ => format!("bc:album_songs:{id}"),
    }
}

pub fn artist_songs(id: &str, page_token: Option<&str>) -> String {
    match page_token {
        Some(token) if !token.is_empty() => format!("bc:artist_songs:{id}:{token}"),
        _ => format!("bc:artist_songs:{id}"),
    }
}

pub fn playlists(fan_id: u64) -> String {
    format!("bc:playlists:{fan_id}")
}

pub fn playlist_songs(fan_id: u64, id: &str, page_token: Option<&str>) -> String {
    match page_token {
        Some(token) if !token.is_empty() => format!("bc:playlist_songs:{fan_id}:{id}:{token}"),
        _ => format!("bc:playlist_songs:{fan_id}:{id}"),
    }
}

/// Returns `"auth"` or `"anon"` for auth-scoped cache keys.
fn auth_scope(logged_in: bool) -> &'static str {
    if logged_in { "auth" } else { "anon" }
}

/// Returns the cache key for Bandcamp Explore recommendations scoped by login state.
pub fn recommendations_explore(logged_in: bool) -> String {
    format!("bc:recommendations:{}:explore", auth_scope(logged_in))
}

/// Returns the cache key for history-seeded Bandcamp recommendations scoped by login state.
pub fn recommendations_history(logged_in: bool, fingerprint: &str) -> String {
    format!(
        "bc:recommendations:{}:history:{fingerprint}",
        auth_scope(logged_in)
    )
}

pub fn lyrics(track_id: &str) -> String {
    format!("bc:lyrics:{track_id}")
}

pub fn cover_song(title: &str, artist: &str) -> String {
    format!(
        "bc:cover:song:{}:{}",
        title.trim().to_lowercase(),
        artist.trim().to_lowercase()
    )
}

pub fn cover_album(name: &str, artist: &str) -> String {
    format!(
        "bc:cover:album:{}:{}",
        name.trim().to_lowercase(),
        artist.trim().to_lowercase()
    )
}

pub fn cover_artist(name: &str) -> String {
    format!("bc:cover:artist:{}", name.trim().to_lowercase())
}

pub fn playback_offline(track_id: &str) -> String {
    format!("bc:playback_offline:{track_id}")
}

pub fn fallback_playback(title: &str, artist: &str) -> String {
    format!(
        "bc:playback_offline_fallback:{}:{}",
        title.trim().to_lowercase(),
        artist.trim().to_lowercase()
    )
}
