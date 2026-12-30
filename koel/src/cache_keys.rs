//! Server-namespaced cache key builders and TTL constants for Koel responses.

/// Cache TTL in seconds for Explore recommendations (1 hour).
pub const RECOMMENDATIONS_EXPLORE_TTL_SECS: u64 = 3600;
/// Cache TTL in seconds for history-seeded recommendations (30 minutes).
pub const RECOMMENDATIONS_HISTORY_TTL_SECS: u64 = 1800;

/// Normalizes a Koel instance URL into a deterministic cache namespace segment.
pub fn server_namespace(koel_url: &str) -> String {
    let trimmed = koel_url.trim().trim_end_matches('/').to_lowercase();
    if trimmed.is_empty() {
        return "default".to_string();
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut last_sep = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' {
            out.push(ch);
            last_sep = false;
        } else if !out.is_empty() && !last_sep {
            out.push('_');
            last_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "default".to_string()
    } else {
        out
    }
}

/// Returns the namespaced cache key for a search query.
pub fn search(koel_url: &str, query: &str) -> String {
    format!(
        "{}:search:{}",
        server_namespace(koel_url),
        query.trim().to_lowercase()
    )
}

/// Returns the namespaced cache key for the user's playlists.
pub fn user_playlists(koel_url: &str) -> String {
    format!("{}:user_playlists", server_namespace(koel_url))
}

/// Returns the namespaced cache key for a playlist's songs page.
pub fn playlist_songs(koel_url: &str, id: &str, page_token: Option<&str>) -> String {
    format!(
        "{}:playlist_songs:{id}:{}",
        server_namespace(koel_url),
        page_token.unwrap_or_default()
    )
}

/// Returns the namespaced cache key for an album's songs page.
pub fn album_songs(koel_url: &str, album_name: &str, page_token: Option<&str>) -> String {
    format!(
        "{}:album_songs:{album_name}:{}",
        server_namespace(koel_url),
        page_token.unwrap_or_default()
    )
}

/// Returns the namespaced cache key for an artist's songs page.
pub fn artist_songs(koel_url: &str, artist_name: &str, page_token: Option<&str>) -> String {
    format!(
        "{}:artist_songs:{artist_name}:{}",
        server_namespace(koel_url),
        page_token.unwrap_or_default()
    )
}

/// Returns the namespaced cache key for offline playback fallback.
pub fn playback_offline(koel_url: &str, track_id: &str) -> String {
    format!(
        "{}:playback_offline:{track_id}",
        server_namespace(koel_url)
    )
}

/// Returns the namespaced cache key for Explore recommendations.
pub fn recommendations_explore(koel_url: &str) -> String {
    format!("{}:explore", server_namespace(koel_url))
}

/// Returns the namespaced cache key for history-seeded recommendations.
pub fn recommendations_history(koel_url: &str, fingerprint: &str) -> String {
    format!("{}:history:{fingerprint}", server_namespace(koel_url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaces_keys_by_koel_url() {
        assert_eq!(server_namespace("http://localhost"), "http_localhost");
        assert_eq!(
            server_namespace("http://localhost:8000/"),
            "http_localhost_8000"
        );
        assert_eq!(
            server_namespace("https://Music.Example.com/koel/"),
            "https_music.example.com_koel"
        );
        assert_eq!(server_namespace("   "), "default");

        assert_eq!(
            recommendations_explore("http://localhost"),
            "http_localhost:explore"
        );
        assert_eq!(
            recommendations_history("http://localhost:8000/", "id1,id2"),
            "http_localhost_8000:history:id1,id2"
        );
        assert_eq!(
            search("https://a.example.com", "Ambient"),
            "https_a.example.com:search:ambient"
        );
    }
}
