#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KoelQuery {
    Song(String),
    Album(String),
    Artist(String),
    Playlist(String),
    ForeignUrl,
    UnsupportedKoelUrl,
    SearchTerm,
}

fn strip_angle_brackets(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(inner) = trimmed.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        return inner.trim();
    }
    trimmed
}

fn parse_origin_and_rest(raw: &str) -> Option<(String, u16, &str, &str)> {
    let lower = raw.to_ascii_lowercase();
    let (default_port, after_scheme) = if lower.starts_with("https://") {
        (443u16, &raw[8..])
    } else if lower.starts_with("http://") {
        (80u16, &raw[7..])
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
        let p = after
            .strip_prefix(':')
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(default_port);
        (h, p)
    } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
        match p_str.parse::<u16>() {
            Ok(p) => (h.to_ascii_lowercase(), p),
            Err(_) => (host_port.to_ascii_lowercase(), default_port),
        }
    } else {
        (host_port.to_ascii_lowercase(), default_port)
    };

    if host.is_empty() {
        return None;
    }

    let (before_hash, fragment) = match remainder.split_once('#') {
        Some((b, f)) => (b, f),
        None => (remainder, ""),
    };
    let path = before_hash.split('?').next().unwrap_or(before_hash);

    Some((host, port, path, fragment))
}

fn clean_id(raw: &str) -> Option<String> {
    let trimmed = raw
        .split(['/', '?', '&', '#'])
        .next()
        .unwrap_or("")
        .trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_route(route: &str) -> Option<KoelQuery> {
    let trimmed = route.split('?').next().unwrap_or(route).trim_matches('/');
    let parts: Vec<&str> = trimmed.split('/').filter(|p| !p.is_empty()).collect();

    match parts.as_slice() {
        ["songs", id] | ["song", id] | ["play", id] | ["api", "songs", id] => {
            clean_id(id).map(KoelQuery::Song)
        }
        ["albums", id] | ["album", id] | ["api", "albums", id] => {
            clean_id(id).map(KoelQuery::Album)
        }
        ["artists", id] | ["artist", id] | ["api", "artists", id] => {
            clean_id(id).map(KoelQuery::Artist)
        }
        ["playlists", id] | ["playlist", id] | ["api", "playlists", id] => {
            clean_id(id).map(KoelQuery::Playlist)
        }
        ["api", "albums", id, "songs"] => clean_id(id).map(KoelQuery::Album),
        ["api", "artists", id, "songs"] => clean_id(id).map(KoelQuery::Artist),
        ["api", "playlists", id, "songs"] => clean_id(id).map(KoelQuery::Playlist),
        _ => None,
    }
}

pub fn classify_query(query: &str, server_url: &str) -> KoelQuery {
    let cleaned = strip_angle_brackets(query);
    if cleaned.is_empty() {
        return KoelQuery::SearchTerm;
    }

    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("spotify:") {
        return KoelQuery::ForeignUrl;
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return KoelQuery::SearchTerm;
    }

    let Some((q_host, q_port, q_path, q_fragment)) = parse_origin_and_rest(cleaned) else {
        return KoelQuery::ForeignUrl;
    };
    let Some((s_host, s_port, s_path, _)) = parse_origin_and_rest(server_url.trim()) else {
        return KoelQuery::ForeignUrl;
    };

    if q_host != s_host || q_port != s_port {
        return KoelQuery::ForeignUrl;
    }

    if !q_fragment.is_empty()
        && let Some(parsed) = parse_route(q_fragment)
    {
        return parsed;
    }

    let base_prefix = s_path.trim_end_matches('/');
    let rel_path = if !base_prefix.is_empty() && q_path.starts_with(base_prefix) {
        &q_path[base_prefix.len()..]
    } else {
        q_path
    };

    parse_route(rel_path).unwrap_or(KoelQuery::UnsupportedKoelUrl)
}
