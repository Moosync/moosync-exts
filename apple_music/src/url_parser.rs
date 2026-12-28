use url::Url;

const APPLE_MUSIC_HOSTS: &[&str] = &["music.apple.com", "beta.music.apple.com"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppleMusicUrl {
    Song(String),
    Album(String),
    Playlist(String),
    Artist(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppleMusicQuery {
    AppleMusic(AppleMusicUrl),
    ForeignUrl,
    UnsupportedAppleUrl,
    SearchTerm,
}

fn strip_angle_brackets(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(inner) = trimmed.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        return inner.trim();
    }
    trimmed
}

fn is_numeric_id(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_digit())
}

fn is_playlist_id(value: &str) -> bool {
    value.starts_with("pl.") && value.len() > 3
}

pub fn classify_query(query: &str) -> AppleMusicQuery {
    let cleaned = strip_angle_brackets(query);
    if cleaned.is_empty() {
        return AppleMusicQuery::SearchTerm;
    }

    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("spotify:") {
        return AppleMusicQuery::ForeignUrl;
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return AppleMusicQuery::SearchTerm;
    }

    let Ok(parsed) = Url::parse(cleaned) else {
        return AppleMusicQuery::ForeignUrl;
    };

    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return AppleMusicQuery::ForeignUrl;
    };

    if !APPLE_MUSIC_HOSTS.contains(&host.as_str()) {
        return AppleMusicQuery::ForeignUrl;
    }

    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();

    let Some(kind_idx) = (if segments.first().is_some_and(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic())) {
        Some(1)
    } else {
        Some(0)
    }) else {
        return AppleMusicQuery::UnsupportedAppleUrl;
    };

    let kind = segments.get(kind_idx).map(|s| s.to_ascii_lowercase());
    let rest = segments.get((kind_idx + 1)..).unwrap_or(&[]);

    match kind.as_deref() {
        Some("song") | Some("music-video") => {
            if let Some(id) = rest.last().copied().filter(|id| is_numeric_id(id)) {
                return AppleMusicQuery::AppleMusic(AppleMusicUrl::Song(id.to_string()));
            }
            AppleMusicQuery::UnsupportedAppleUrl
        }
        Some("album") => {
            if let Some((_, song_id)) = parsed
                .query_pairs()
                .find(|(k, v)| k == "i" && is_numeric_id(v))
            {
                return AppleMusicQuery::AppleMusic(AppleMusicUrl::Song(song_id.into_owned()));
            }
            if let Some(id) = rest.last().copied().filter(|id| is_numeric_id(id)) {
                return AppleMusicQuery::AppleMusic(AppleMusicUrl::Album(id.to_string()));
            }
            AppleMusicQuery::UnsupportedAppleUrl
        }
        Some("playlist") => {
            if let Some(id) = rest.last().copied().filter(|id| is_playlist_id(id)) {
                return AppleMusicQuery::AppleMusic(AppleMusicUrl::Playlist(id.to_string()));
            }
            AppleMusicQuery::UnsupportedAppleUrl
        }
        Some("artist") => {
            if let Some(id) = rest.last().copied().filter(|id| is_numeric_id(id)) {
                return AppleMusicQuery::AppleMusic(AppleMusicUrl::Artist(id.to_string()));
            }
            AppleMusicQuery::UnsupportedAppleUrl
        }
        _ => AppleMusicQuery::UnsupportedAppleUrl,
    }
}
