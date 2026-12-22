use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JellyfinQuery {
    ItemId(String),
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

fn extract_fragment_item_id(fragment: &str) -> Option<String> {
    let cleaned = fragment.trim().trim_start_matches('!').trim_start_matches('/');
    let (route, query) = cleaned.split_once('?')?;
    let route_lower = route.trim_matches('/').to_ascii_lowercase();
    if !matches!(route_lower.as_str(), "details" | "item" | "music") {
        return None;
    }
    let dummy = Url::parse(&format!("http://localhost/?{query}")).ok()?;
    dummy
        .query_pairs()
        .find(|(k, v)| k.eq_ignore_ascii_case("id") && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_string())
}

fn extract_path_item_id(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for (idx, seg) in parts.iter().enumerate() {
        if seg.eq_ignore_ascii_case("items") || seg.eq_ignore_ascii_case("audio") {
            if let Some(id) = parts.get(idx + 1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                return Some(id.to_string());
            }
        }
    }
    None
}

pub fn classify_query(query: &str, server_url: &str) -> JellyfinQuery {
    let cleaned = strip_angle_brackets(query);
    if cleaned.is_empty() {
        return JellyfinQuery::SearchTerm;
    }

    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("spotify:") {
        return JellyfinQuery::ForeignUrl;
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return JellyfinQuery::SearchTerm;
    }

    let Ok(parsed_query) = Url::parse(cleaned) else {
        return JellyfinQuery::ForeignUrl;
    };
    let Ok(parsed_server) = Url::parse(server_url.trim()) else {
        return JellyfinQuery::ForeignUrl;
    };

    if !same_origin(&parsed_query, &parsed_server) {
        return JellyfinQuery::ForeignUrl;
    }

    if let Some(fragment) = parsed_query.fragment()
        && let Some(id) = extract_fragment_item_id(fragment)
    {
        return JellyfinQuery::ItemId(id);
    }

    if let Some(id) = extract_path_item_id(parsed_query.path()) {
        return JellyfinQuery::ItemId(id);
    }

    JellyfinQuery::UnsupportedServerUrl
}
