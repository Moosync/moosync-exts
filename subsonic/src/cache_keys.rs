pub fn search(namespace: &str, query: &str) -> String {
    format!("subsonic:{namespace}:search:{}", query.trim().to_lowercase())
}

pub fn playlists(namespace: &str) -> String {
    format!("subsonic:{namespace}:playlists")
}

pub fn playlist_songs(namespace: &str, playlist_id: &str, page_token: Option<&str>) -> String {
    match page_token.filter(|token| !token.is_empty()) {
        Some(token) => format!("subsonic:{namespace}:playlist:{playlist_id}:p:{token}"),
        None => format!("subsonic:{namespace}:playlist:{playlist_id}"),
    }
}

pub fn artist_songs(namespace: &str, artist_key: &str, page_token: Option<&str>) -> String {
    match page_token.filter(|token| !token.is_empty()) {
        Some(token) => {
            format!(
                "subsonic:{namespace}:artist:{}:p:{token}",
                artist_key.trim().to_lowercase()
            )
        }
        None => format!(
            "subsonic:{namespace}:artist:{}",
            artist_key.trim().to_lowercase()
        ),
    }
}

pub fn album_songs(namespace: &str, album_key: &str) -> String {
    format!(
        "subsonic:{namespace}:album:{}",
        album_key.trim().to_lowercase()
    )
}

pub fn song(namespace: &str, song_id: &str) -> String {
    format!("subsonic:{namespace}:song:{song_id}")
}

pub fn recommendations(namespace: &str, fingerprint: Option<&str>) -> String {
    match fingerprint.filter(|fp| !fp.is_empty()) {
        Some(fp) => format!("subsonic:{namespace}:recs:{fp}"),
        None => format!("subsonic:{namespace}:recs:default"),
    }
}

pub fn lyrics(namespace: &str, key: &str) -> String {
    format!(
        "subsonic:{namespace}:lyrics:{}",
        key.trim().to_lowercase()
    )
}

pub fn cover_art(namespace: &str, kind: &str, key: &str) -> String {
    format!(
        "subsonic:{namespace}:cover:{kind}:{}",
        key.trim().to_lowercase()
    )
}
