use url::Url;

const SPOTIFY_HOSTS: &[&str] = &["open.spotify.com", "play.spotify.com", "spotify.com"];
const SPOTIFY_SHORT_HOSTS: &[&str] = &["spotify.link", "spoti.fi"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedSpotifyUrl {
    Track(String),
    Album(String),
    Artist(String),
    Playlist(String),
    ShortLink(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryKind {
    Spotify(ParsedSpotifyUrl),
    ForeignUrl,
    UnsupportedSpotifyUrl,
    SearchTerm,
}

fn strip_angle_brackets(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(inner) = trimmed.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        return inner.trim();
    }
    trimmed
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())
}

fn parse_spotify_uri(input: &str) -> Option<QueryKind> {
    let lower = input.to_ascii_lowercase();
    if !lower.starts_with("spotify:") {
        return None;
    }
    let parts: Vec<&str> = input.split(':').collect();
    if parts.len() == 3 && is_valid_id(parts[2]) {
        let kind = parts[1].to_ascii_lowercase();
        let id = parts[2].to_string();
        return Some(match kind.as_str() {
            "track" => QueryKind::Spotify(ParsedSpotifyUrl::Track(id)),
            "album" => QueryKind::Spotify(ParsedSpotifyUrl::Album(id)),
            "artist" => QueryKind::Spotify(ParsedSpotifyUrl::Artist(id)),
            "playlist" => QueryKind::Spotify(ParsedSpotifyUrl::Playlist(id)),
            _ => QueryKind::UnsupportedSpotifyUrl,
        });
    }
    if parts.len() == 5
        && parts[1].eq_ignore_ascii_case("user")
        && parts[3].eq_ignore_ascii_case("playlist")
        && is_valid_id(parts[4])
    {
        return Some(QueryKind::Spotify(ParsedSpotifyUrl::Playlist(
            parts[4].to_string(),
        )));
    }
    Some(QueryKind::UnsupportedSpotifyUrl)
}

fn normalize_spotify_segments(segments: Vec<&str>) -> Vec<&str> {
    let mut start = 0;
    if let Some(first) = segments.get(start)
        && first.starts_with("intl-")
    {
        start += 1;
    }
    if let Some(next) = segments.get(start)
        && next.eq_ignore_ascii_case("embed")
    {
        start += 1;
    }
    segments[start..].to_vec()
}

pub fn classify_query(query: &str) -> QueryKind {
    let cleaned = strip_angle_brackets(query);
    if cleaned.is_empty() {
        return QueryKind::SearchTerm;
    }

    if let Some(uri_kind) = parse_spotify_uri(cleaned) {
        return uri_kind;
    }

    let lower = cleaned.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return QueryKind::SearchTerm;
    }

    let Ok(parsed) = Url::parse(cleaned) else {
        return QueryKind::ForeignUrl;
    };

    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return QueryKind::ForeignUrl;
    };

    if SPOTIFY_SHORT_HOSTS.contains(&host.as_str()) {
        return QueryKind::Spotify(ParsedSpotifyUrl::ShortLink(cleaned.to_string()));
    }

    if !SPOTIFY_HOSTS.contains(&host.as_str()) {
        return QueryKind::ForeignUrl;
    }

    let raw_segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();
    let segments = normalize_spotify_segments(raw_segments);

    match segments.as_slice() {
        ["user", _, "playlist", id, ..] if is_valid_id(id) => {
            QueryKind::Spotify(ParsedSpotifyUrl::Playlist((*id).to_string()))
        }
        [kind, id, ..] if is_valid_id(id) => match kind.to_ascii_lowercase().as_str() {
            "track" => QueryKind::Spotify(ParsedSpotifyUrl::Track((*id).to_string())),
            "album" => QueryKind::Spotify(ParsedSpotifyUrl::Album((*id).to_string())),
            "artist" => QueryKind::Spotify(ParsedSpotifyUrl::Artist((*id).to_string())),
            "playlist" => QueryKind::Spotify(ParsedSpotifyUrl::Playlist((*id).to_string())),
            _ => QueryKind::UnsupportedSpotifyUrl,
        },
        _ => QueryKind::UnsupportedSpotifyUrl,
    }
}
