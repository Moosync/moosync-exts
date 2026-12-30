pub const SEARCH_PREFIX: &str = "search:";
pub const SONG_PREFIX: &str = "song:";
pub const USER_PLAYLISTS_KEY: &str = "user_playlists";
pub const PLAYLIST_SONGS_PREFIX: &str = "playlist_songs:";
pub const ALBUM_SONGS_PREFIX: &str = "album_songs:";
pub const ARTIST_SONGS_PREFIX: &str = "artist_songs:";
pub const RECOMMENDATIONS_KEY: &str = "recommendations";
/// Cache TTL in seconds for Explore recommendations (1 hour).
pub const RECOMMENDATIONS_EXPLORE_TTL_SECS: u64 = 3600;
/// Cache TTL in seconds for history-seeded recommendations (30 minutes).
pub const RECOMMENDATIONS_HISTORY_TTL_SECS: u64 = 1800;
pub const FALLBACK_PLAYBACK_PREFIX: &str = "fallback_playback:";

pub fn search(term: &str) -> String {
    format!("{SEARCH_PREFIX}{}", term.trim().to_lowercase())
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

pub fn artist_songs_for_artist(
    artist_id: Option<&str>,
    artist_name: Option<&str>,
    page_token: Option<&str>,
) -> Option<String> {
    if let Some(id) = artist_id.map(str::trim).filter(|id| !id.is_empty()) {
        return Some(artist_songs(id, page_token));
    }
    if let Some(name) = artist_name.map(str::trim).filter(|name| !name.is_empty()) {
        return Some(artist_songs(&format!("name:{}", name.to_lowercase()), page_token));
    }
    None
}

/// Returns `"auth"` or `"anon"` for auth-scoped cache keys.
fn auth_scope(logged_in: bool) -> &'static str {
    if logged_in { "auth" } else { "anon" }
}

/// Returns the cache key for Explore recommendations scoped by login state.
pub fn recommendations_explore(logged_in: bool) -> String {
    format!("{RECOMMENDATIONS_KEY}:{}:explore", auth_scope(logged_in))
}

/// Returns the cache key for history-seeded recommendations scoped by login state.
pub fn recommendations_history(logged_in: bool, history_key: &str) -> String {
    format!(
        "{RECOMMENDATIONS_KEY}:{}:history:{history_key}",
        auth_scope(logged_in)
    )
}

pub fn fallback_playback(query: &str) -> String {
    format!("{FALLBACK_PLAYBACK_PREFIX}{}", query.trim().to_lowercase())
}
