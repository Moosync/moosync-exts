//! Namespaced cache key builders and TTL constants for Subsonic responses.

pub const SEARCH_CACHE_TTL_SECS: u64 = 3600;
pub const PLAYLIST_CACHE_TTL_SECS: u64 = 1800;
pub const ALBUM_CACHE_TTL_SECS: u64 = 86400;
pub const ARTIST_CACHE_TTL_SECS: u64 = 43200;
pub const SONG_CACHE_TTL_SECS: u64 = 86400;
/// Cache TTL in seconds for Explore recommendations (1 hour).
pub const RECS_EXPLORE_CACHE_TTL_SECS: u64 = 3600;
/// Cache TTL in seconds for history-seeded recommendations (30 minutes).
pub const RECS_HISTORY_CACHE_TTL_SECS: u64 = 1800;

/// Formats a cache key for a paginated entity collection.
fn paginated_key(namespace: &str, kind: &str, key: &str, page_token: Option<&str>) -> String {
    match page_token.filter(|token| !token.is_empty()) {
        Some(token) => format!("subsonic:{namespace}:{kind}:{key}:p:{token}"),
        None => format!("subsonic:{namespace}:{kind}:{key}"),
    }
}

/// Returns the cache key for a search query within `namespace`.
pub fn search(namespace: &str, query: &str) -> String {
    format!("subsonic:{namespace}:search:{}", query.trim().to_lowercase())
}

/// Returns the cache key for the user's playlist list within `namespace`.
pub fn playlists(namespace: &str) -> String {
    format!("subsonic:{namespace}:playlists")
}

/// Returns the cache key for a playlist's tracks, optionally scoped by `page_token`.
pub fn playlist_songs(namespace: &str, playlist_id: &str, page_token: Option<&str>) -> String {
    paginated_key(namespace, "playlist", playlist_id, page_token)
}

/// Returns the cache key for an artist's tracks, optionally scoped by `page_token`.
pub fn artist_songs(namespace: &str, artist_key: &str, page_token: Option<&str>) -> String {
    let normalized = artist_key.trim().to_lowercase();
    paginated_key(namespace, "artist", &normalized, page_token)
}

/// Returns the cache key for an album's tracks within `namespace`, optionally scoped by `page_token`.
pub fn album_songs(namespace: &str, album_key: &str, page_token: Option<&str>) -> String {
    let normalized = album_key.trim().to_lowercase();
    paginated_key(namespace, "album", &normalized, page_token)
}

/// Returns the cache key for a single song lookup by raw ID.
pub fn song(namespace: &str, song_id: &str) -> String {
    format!("subsonic:{namespace}:song:{song_id}")
}

/// Returns the cache key for Explore recommendations within `namespace`.
pub fn recommendations_explore(namespace: &str) -> String {
    format!("subsonic:{namespace}:recs:explore")
}

/// Returns the cache key for history-seeded recommendations within `namespace`.
pub fn recommendations_history(namespace: &str, fingerprint: &str) -> String {
    format!("subsonic:{namespace}:recs:history:{fingerprint}")
}

/// Returns the cache key for lyrics lookup within `namespace`.
pub fn lyrics(namespace: &str, key: &str) -> String {
    format!("subsonic:{namespace}:lyrics:{}", key.trim().to_lowercase())
}

/// Returns the cache key for cover art URLs of an entity `kind` (`song`, `album`, or `artist`).
pub fn cover_art(namespace: &str, kind: &str, key: &str) -> String {
    format!(
        "subsonic:{namespace}:cover:{kind}:{}",
        key.trim().to_lowercase()
    )
}

/// Returns the infinite-TTL offline playback cache key for a Subsonic song ID.
pub fn playback_offline(namespace: &str, song_id: &str) -> String {
    format!("subsonic:{namespace}:playback_offline:{song_id}")
}

/// Returns the infinite-TTL offline playback cache key for a fallback-matched song.
pub fn fallback_playback(namespace: &str, title: &str, artist: &str) -> String {
    format!(
        "subsonic:{namespace}:playback_offline_fallback:{}:{}",
        title.trim().to_lowercase(),
        artist.trim().to_lowercase()
    )
}
