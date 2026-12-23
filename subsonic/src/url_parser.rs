use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubsonicQuery {
    Song(String),
    Album(String),
    Artist(String),
    Playlist(String),
    GenericItem(String),
    ForeignUrl,
    UnsupportedServerUrl,
    SearchTerm,
}

fn strip_angle_brackets(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(inner) = trimmed.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        return inner.trim();
    }
    trimmed
}

fn same_origin(a: &Url, b: &Url) -> bool {
    let host_a = a.host_str().map(|h| h.to_ascii_lowercase());
    let host_b = b.host_str().map(|h| h.to_ascii_lowercase());
    host_a.is_some()
        && host_a == host_b
        && a.port_or_known_default() == b.port_or_known_default()
}

fn get_query_id(parsed: &Url) -> Option<String> {
    parsed
        .query_pairs()
        .find(|(k, v)| k.eq_ignore_ascii_case("id") && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_string())
}

fn parse_navidrome_fragment(fragment: &str) -> Option<SubsonicQuery> {
    let trimmed = fragment.split('?').next().unwrap_or(fragment).trim_matches('/');
    let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        ["song", id] | ["song", id, "show"] if !id.is_empty() => {
            Some(SubsonicQuery::Song((*id).to_string()))
        }
        ["album", id] | ["album", id, "show"] if !id.is_empty() => {
            Some(SubsonicQuery::Album((*id).to_string()))
        }
        ["artist", id] | ["artist", id, "show"] if !id.is_empty() => {
            Some(SubsonicQuery::Artist((*id).to_string()))
        }
        ["playlist", id] | ["playlist", id, "show"] if !id.is_empty() => {
            Some(SubsonicQuery::Playlist((*id).to_string()))
        }
        _ => None,
    }
}

fn parse_rest_or_web_path(parsed: &Url) -> Option<SubsonicQuery> {
    let parts: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();
    let lower_last = parts.last()?.to_ascii_lowercase();
    let id = get_query_id(parsed)?;

    if lower_last == "main.view" {
        return Some(SubsonicQuery::GenericItem(id));
    }
    let has_rest = parts.iter().any(|p| p.eq_ignore_ascii_case("rest"));
    if !has_rest {
        return None;
    }

    let endpoint = lower_last.strip_suffix(".view").unwrap_or(&lower_last);
    match endpoint {
        "getsong" | "stream" | "download" => Some(SubsonicQuery::Song(id)),
        "getalbum" => Some(SubsonicQuery::Album(id)),
        "getartist" => Some(SubsonicQuery::Artist(id)),
        "getplaylist" => Some(SubsonicQuery::Playlist(id)),
        _ => None,
    }
}

pub fn classify_query(query: &str, server_url: Option<&str>) -> SubsonicQuery {
    let cleaned = strip_angle_brackets(query);
    if cleaned.is_empty() {
        return SubsonicQuery::SearchTerm;
    }

    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("spotify:") {
        return SubsonicQuery::ForeignUrl;
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return SubsonicQuery::SearchTerm;
    }

    let Ok(parsed_query) = Url::parse(cleaned) else {
        return SubsonicQuery::ForeignUrl;
    };
    let Some(server) = server_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return SubsonicQuery::ForeignUrl;
    };
    let Ok(parsed_server) = Url::parse(server) else {
        return SubsonicQuery::ForeignUrl;
    };

    if !same_origin(&parsed_query, &parsed_server) {
        return SubsonicQuery::ForeignUrl;
    }

    if let Some(fragment) = parsed_query.fragment()
        && let Some(matched) = parse_navidrome_fragment(fragment)
    {
        return matched;
    }

    parse_rest_or_web_path(&parsed_query).unwrap_or(SubsonicQuery::UnsupportedServerUrl)
}
