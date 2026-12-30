//! Cache key builders and TTL constants for Apple Music responses.

pub const SEARCH_PREFIX: &str = "search:";
pub const SONG_PREFIX: &str = "song:";
pub const USER_PLAYLISTS_KEY: &str = "user_playlists";
pub const PLAYLIST_SONGS_PREFIX: &str = "playlist_songs:";
pub const ALBUM_SONGS_PREFIX: &str = "album_songs:";
pub const ARTIST_SONGS_PREFIX: &str = "artist_songs:";
pub const PLAYBACK_OFFLINE_PREFIX: &str = "playback_offline:";
pub const FALLBACK_MATCH_PREFIX: &str = "fallback_match:";

/// Cache TTL in seconds for Explore recommendations (1 hour).
pub const RECOMMENDATIONS_EXPLORE_TTL_SECS: u64 = 3600;
/// Cache TTL in seconds for history-seeded recommendations (30 minutes).
pub const RECOMMENDATIONS_HISTORY_TTL_SECS: u64 = 1800;

/// Returns `"auth"` or `"anon"` for auth-scoped cache keys.
fn auth_scope(authenticated: bool) -> &'static str {
    if authenticated { "auth" } else { "anon" }
}

/// Normalizes an Apple Music storefront code, defaulting to `"us"` when empty.
fn normalized_storefront(storefront: &str) -> String {
    let trimmed = storefront.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        "us".to_string()
    } else {
        trimmed
    }
}

pub fn search(query: &str) -> String {
    format!("{SEARCH_PREFIX}{}", query.trim().to_lowercase())
}

pub fn song(id: &str) -> String {
    format!("{SONG_PREFIX}{id}")
}

pub fn user_playlists() -> String {
    USER_PLAYLISTS_KEY.to_string()
}

pub fn playlist_songs(id: &str, page_token: Option<&str>) -> String {
    format!(
        "{PLAYLIST_SONGS_PREFIX}{id}:{}",
        page_token.unwrap_or_default()
    )
}

pub fn album_songs(id: &str, page_token: Option<&str>) -> String {
    format!("{ALBUM_SONGS_PREFIX}{id}:{}", page_token.unwrap_or_default())
}

pub fn artist_songs(id: &str, page_token: Option<&str>) -> String {
    format!(
        "{ARTIST_SONGS_PREFIX}{id}:{}",
        page_token.unwrap_or_default()
    )
}

/// Returns the cache key for Explore recommendations scoped by login status and storefront.
pub fn recommendations_explore(authenticated: bool, storefront: &str) -> String {
    format!(
        "{}:{}:explore",
        auth_scope(authenticated),
        normalized_storefront(storefront)
    )
}

/// Returns the cache key for history-seeded recommendations scoped by login status and storefront.
pub fn recommendations_history(authenticated: bool, storefront: &str, fingerprint: &str) -> String {
    format!(
        "{}:{}:history:{fingerprint}",
        auth_scope(authenticated),
        normalized_storefront(storefront)
    )
}

pub fn playback_offline(catalog_id: &str) -> String {
    format!("{PLAYBACK_OFFLINE_PREFIX}{catalog_id}")
}

pub fn fallback_match(query: &str) -> String {
    format!("{FALLBACK_MATCH_PREFIX}{}", query.trim().to_lowercase())
}
