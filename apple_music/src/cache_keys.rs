pub const SEARCH_PREFIX: &str = "search:";
pub const SONG_PREFIX: &str = "song:";
pub const USER_PLAYLISTS_KEY: &str = "user_playlists";
pub const PLAYLIST_SONGS_PREFIX: &str = "playlist_songs:";
pub const ALBUM_SONGS_PREFIX: &str = "album_songs:";
pub const ARTIST_SONGS_PREFIX: &str = "artist_songs:";
pub const RECOMMENDATIONS_KEY: &str = "recommendations";
pub const PLAYBACK_OFFLINE_PREFIX: &str = "playback_offline:";
pub const FALLBACK_MATCH_PREFIX: &str = "fallback_match:";
pub const DRM_KEY_PREFIX: &str = "drm_key:";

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

pub fn recommendations() -> String {
    RECOMMENDATIONS_KEY.to_string()
}

pub fn playback_offline(catalog_id: &str) -> String {
    format!("{PLAYBACK_OFFLINE_PREFIX}{catalog_id}")
}

pub fn fallback_match(query: &str) -> String {
    format!("{FALLBACK_MATCH_PREFIX}{}", query.trim().to_lowercase())
}

pub fn drm_key_secure(catalog_id: &str) -> String {
    format!("{DRM_KEY_PREFIX}{catalog_id}")
}
