use url::Url;

const SOUNDCLOUD_HOSTS: &[&str] = &[
    "soundcloud.com",
    "www.soundcloud.com",
    "m.soundcloud.com",
    "on.soundcloud.com",
    "api.soundcloud.com",
    "api-v2.soundcloud.com",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundcloudQuery {
    Url(String),
    ForeignUrl,
    SearchTerm,
}

fn strip_angle_brackets(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(inner) = trimmed.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        return inner.trim();
    }
    trimmed
}

fn normalize_host(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

pub fn is_short_link(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    parsed
        .host_str()
        .is_some_and(|host| normalize_host(host) == "on.soundcloud.com")
}

pub fn normalize_soundcloud_url(raw_url: &str) -> Option<String> {
    let mut parsed = Url::parse(raw_url.trim()).ok()?;
    let host = normalize_host(parsed.host_str()?);
    if !SOUNDCLOUD_HOSTS.contains(&host.as_str()) {
        return None;
    }
    if host == "m.soundcloud.com" {
        parsed.set_host(Some("soundcloud.com")).ok()?;
    }
    Some(parsed.to_string())
}

pub fn classify_query(query: &str) -> SoundcloudQuery {
    let cleaned = strip_angle_brackets(query);
    if cleaned.is_empty() {
        return SoundcloudQuery::SearchTerm;
    }

    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("spotify:") {
        return SoundcloudQuery::ForeignUrl;
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return SoundcloudQuery::SearchTerm;
    }

    match normalize_soundcloud_url(cleaned) {
        Some(url) => SoundcloudQuery::Url(url),
        None => SoundcloudQuery::ForeignUrl,
    }
}
