const SEARCH_PREFIX: &str = "search:";
const SEARCH_AUTH_PREFIX: &str = "search:auth:";
const USER_PLAYLISTS_KEY: &str = "user_playlists";
const LIKED_TRACKS_PREFIX: &str = "liked_tracks:";
const PLAYLIST_SONGS_PREFIX: &str = "playlist_songs:";
const ALBUM_SONGS_PREFIX: &str = "album_songs:";
const ARTIST_SONGS_PREFIX: &str = "artist_songs:";
const PLAYBACK_PREFIX: &str = "playback:";
const PLAYBACK_OFFLINE_PREFIX: &str = "playback_offline:";
const FALLBACK_TRACK_PREFIX: &str = "fallback_track:";

/// Cache TTL in seconds for Explore recommendations (1 hour).
pub const RECOMMENDATIONS_EXPLORE_TTL_SECS: u64 = 3600;
/// Cache TTL in seconds for history-seeded recommendations (30 minutes).
pub const RECOMMENDATIONS_HISTORY_TTL_SECS: u64 = 1800;

/// Returns `"auth"` or `"anon"` for auth-scoped cache keys.
fn auth_scope(authenticated: bool) -> &'static str {
    if authenticated { "auth" } else { "anon" }
}

/// Returns the cache key for Explore recommendations scoped by login status.
pub fn recommendations_explore(authenticated: bool) -> String {
    format!("recommendations:{}:explore", auth_scope(authenticated))
}

/// Returns the cache key for history-seeded recommendations scoped by login status.
pub fn recommendations_history(authenticated: bool, fingerprint: &str) -> String {
    format!(
        "recommendations:{}:history:{fingerprint}",
        auth_scope(authenticated)
    )
}

pub fn search(query: &str, authenticated: bool) -> String {
    let prefix = if authenticated {
        SEARCH_AUTH_PREFIX
    } else {
        SEARCH_PREFIX
    };
    format!("{prefix}{}", query.trim().to_lowercase())
}

pub fn user_playlists() -> String {
    USER_PLAYLISTS_KEY.to_string()
}

pub fn liked_tracks(page_token: Option<&str>) -> String {
    match page_token.filter(|t| !t.is_empty()) {
        Some(token) => format!("{LIKED_TRACKS_PREFIX}{token}"),
        None => format!("{LIKED_TRACKS_PREFIX}first"),
    }
}

pub fn playlist_songs(id: &str) -> String {
    format!("{PLAYLIST_SONGS_PREFIX}{id}")
}

pub fn album_songs(id: &str) -> String {
    format!("{ALBUM_SONGS_PREFIX}{id}")
}

pub fn artist_songs(id: &str, page_token: Option<&str>) -> String {
    match page_token.filter(|t| !t.is_empty()) {
        Some(token) => format!("{ARTIST_SONGS_PREFIX}{id}:{token}"),
        None => format!("{ARTIST_SONGS_PREFIX}{id}"),
    }
}

pub fn playback(track_id: i64) -> String {
    format!("{PLAYBACK_PREFIX}{track_id}")
}

pub fn playback_offline(track_id: i64) -> String {
    format!("{PLAYBACK_OFFLINE_PREFIX}{track_id}")
}

pub fn fallback_track(query: &str) -> String {
    format!("{FALLBACK_TRACK_PREFIX}{}", query.trim().to_lowercase())
}
