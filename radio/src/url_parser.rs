#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RadioQuery {
    StationUuid(String),
    Tag(String),
    StreamUrl(String),
    ForeignUrl,
    SearchTerm,
}

const STREAM_EXTENSIONS: &[&str] = &[
    ".mp3", ".aac", ".aacp", ".ogg", ".oga", ".opus", ".flac", ".m3u", ".m3u8", ".pls", ".xspf",
    ".wav",
];

const STREAM_PORTS: &[u16] = &[8000, 8001, 8080, 8443, 9000];

const KNOWN_FOREIGN_DOMAINS: &[&str] = &[
    "spotify.com",
    "spotify.link",
    "spoti.fi",
    "youtube.com",
    "youtu.be",
    "soundcloud.com",
    "music.apple.com",
    "apple.com",
    "tidal.com",
    "deezer.com",
    "bandcamp.com",
];

fn strip_angle_brackets(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(inner) = trimmed.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        return inner.trim();
    }
    trimmed
}

fn parse_url_parts(raw: &str) -> Option<(String, Option<u16>, &str, &str)> {
    let lower = raw.to_ascii_lowercase();
    let after_scheme = if lower.starts_with("https://") {
        &raw[8..]
    } else if lower.starts_with("http://") {
        &raw[7..]
    } else {
        return None;
    };

    let authority_end = after_scheme
        .find(|c| matches!(c, '/' | '?' | '#'))
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    let remainder = &after_scheme[authority_end..];

    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = if let Some(bracketed) = host_port.strip_prefix('[') {
        let end = bracketed.find(']')?;
        let h = bracketed[..end].to_ascii_lowercase();
        let after = &bracketed[end + 1..];
        let p = after.strip_prefix(':').and_then(|s| s.parse::<u16>().ok());
        (h, p)
    } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
        match p_str.parse::<u16>() {
            Ok(p) => (h.to_ascii_lowercase(), Some(p)),
            Err(_) => (host_port.to_ascii_lowercase(), None),
        }
    } else {
        (host_port.to_ascii_lowercase(), None)
    };

    if host.is_empty() {
        return None;
    }

    let before_hash = remainder.split('#').next().unwrap_or(remainder);
    let (path, query) = match before_hash.split_once('?') {
        Some((p, q)) => (p, q),
        None => (before_hash, ""),
    };
    Some((host, port, path, query))
}

fn is_radio_browser_host(host: &str) -> bool {
    let h = host.trim_end_matches('.');
    h == "radio-browser.info"
        || h == "www.radio-browser.info"
        || h == "api.radio-browser.info"
        || h.ends_with(".api.radio-browser.info")
}

fn is_known_foreign_host(host: &str) -> bool {
    let h = host.trim_end_matches('.');
    KNOWN_FOREIGN_DOMAINS
        .iter()
        .any(|domain| h == *domain || h.ends_with(&format!(".{domain}")))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn get_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            let decoded = percent_decode(v).trim().to_string();
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn is_stream_url(host: &str, port: Option<u16>, path: &str) -> bool {
    let lower_path = path.to_ascii_lowercase();
    if STREAM_EXTENSIONS.iter().any(|ext| lower_path.ends_with(ext)) {
        return true;
    }
    if host.starts_with("stream.")
        || host.starts_with("radio.")
        || host.contains("icecast")
        || host.contains("shoutcast")
    {
        return true;
    }
    if lower_path.contains("/stream")
        || lower_path.contains("/live")
        || lower_path.contains("/radio")
        || lower_path.contains("/listen")
    {
        return true;
    }
    if let Some(p) = port
        && STREAM_PORTS.contains(&p)
    {
        return true;
    }
    false
}

pub fn classify_query(query: &str) -> RadioQuery {
    let cleaned = strip_angle_brackets(query);
    if cleaned.is_empty() {
        return RadioQuery::SearchTerm;
    }

    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("spotify:") {
        return RadioQuery::ForeignUrl;
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return RadioQuery::SearchTerm;
    }

    let Some((host, port, path, query_str)) = parse_url_parts(cleaned) else {
        return RadioQuery::ForeignUrl;
    };

    if is_radio_browser_host(&host) {
        let parts: Vec<&str> = path
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        return match parts.as_slice() {
            ["history", uuid] | ["station", uuid] | ["json", "stations", "byuuid", uuid]
                if !uuid.is_empty() =>
            {
                RadioQuery::StationUuid((*uuid).to_string())
            }
            ["tags", tag] if !tag.is_empty() => RadioQuery::Tag(percent_decode(tag)),
            ["search"] => match get_query_param(query_str, "tag") {
                Some(tag) => RadioQuery::Tag(tag),
                None => RadioQuery::ForeignUrl,
            },
            _ => RadioQuery::ForeignUrl,
        };
    }

    if is_known_foreign_host(&host) {
        return RadioQuery::ForeignUrl;
    }

    if is_stream_url(&host, port, path) {
        return RadioQuery::StreamUrl(cleaned.to_string());
    }

    RadioQuery::ForeignUrl
}

pub fn derive_stream_title(raw_url: &str) -> String {
    let Some((host, _, path, _)) = parse_url_parts(raw_url.trim()) else {
        return raw_url.trim().to_string();
    };
    let last_segment = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim();
    if !last_segment.is_empty() && last_segment != "/" {
        let decoded = percent_decode(last_segment);
        let stripped = STREAM_EXTENSIONS
            .iter()
            .find_map(|ext| {
                let lower = decoded.to_ascii_lowercase();
                lower
                    .strip_suffix(ext)
                    .map(|_| decoded[..decoded.len() - ext.len()].to_string())
            })
            .unwrap_or(decoded);
        if !stripped.trim().is_empty() {
            return format!("{} ({host})", stripped.trim());
        }
    }
    host
}
