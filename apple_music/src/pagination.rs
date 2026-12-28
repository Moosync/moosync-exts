use url::Url;

pub const ARTIST_SONGS_PAGE_LIMIT: usize = 50;
pub const TRACKS_PAGE_LIMIT: usize = 100;
pub const PLAYLISTS_PAGE_LIMIT: usize = 100;
const AMP_PLACEHOLDER_ORIGIN: &str = "https://amp-api.music.apple.com";

pub fn validate_page_token(token: &str) -> Result<&str, String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("Page token cannot be empty".to_string());
    }
    if !trimmed.starts_with("/v1/") {
        return Err(format!("Invalid Apple Music page token: {trimmed}"));
    }
    if trimmed.contains("://") || trimmed.contains("..") {
        return Err(format!("Unsafe Apple Music page token: {trimmed}"));
    }
    Ok(trimmed)
}

pub fn ensure_limit_param(path: &str, default_limit: usize) -> String {
    let full = format!("{AMP_PLACEHOLDER_ORIGIN}{path}");
    let Ok(mut parsed) = Url::parse(&full) else {
        return path.to_string();
    };
    let has_limit = parsed.query_pairs().any(|(key, _)| key == "limit");
    if !has_limit {
        parsed
            .query_pairs_mut()
            .append_pair("limit", &default_limit.to_string());
    }
    match parsed.query() {
        Some(query) if !query.is_empty() => format!("{}?{query}", parsed.path()),
        _ => parsed.path().to_string(),
    }
}

pub fn resolve_page_path(
    initial_path: &str,
    page_token: Option<&str>,
    default_limit: usize,
) -> Result<String, String> {
    if let Some(token) = page_token.map(str::trim).filter(|s| !s.is_empty()) {
        let valid = validate_page_token(token)?;
        return Ok(ensure_limit_param(valid, default_limit));
    }
    Ok(ensure_limit_param(initial_path, default_limit))
}

pub fn extract_next_page_token(
    next_raw: Option<&str>,
    current_path: &str,
    items_empty: bool,
    default_limit: usize,
) -> Option<String> {
    if items_empty {
        return None;
    }
    let valid = validate_page_token(next_raw?).ok()?;
    let next_path = ensure_limit_param(valid, default_limit);
    let normalized_current = ensure_limit_param(current_path, default_limit);
    if next_path == normalized_current {
        return None;
    }
    Some(next_path)
}
