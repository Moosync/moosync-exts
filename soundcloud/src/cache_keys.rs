const SEARCH_PREFIX: &str = "search:";
const PLAYLIST_SONGS_PREFIX: &str = "playlist_songs:";
const ALBUM_SONGS_PREFIX: &str = "album_songs:";
const ARTIST_SONGS_PREFIX: &str = "artist_songs:";

pub fn search(query: &str) -> String {
    format!("{SEARCH_PREFIX}{}", query.trim().to_lowercase())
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
