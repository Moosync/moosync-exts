use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use serde_json::Value;
use url::form_urlencoded;

pub const OAUTH_TOKEN_KEY: &str = "oauth_token";
pub const OAUTH_REFRESH_TOKEN_KEY: &str = "oauth_refresh_token";
pub const WIDEVINE_WVD_KEY: &str = "widevine_wvd";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundcloudTokens {
    pub oauth_token: String,
    pub refresh_token: Option<String>,
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}

fn strip_auth_prefix(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("OAuth ")
        .or_else(|| trimmed.strip_prefix("oauth "))
        .or_else(|| trimmed.strip_prefix("Bearer "))
        .or_else(|| trimmed.strip_prefix("bearer "))
    {
        return rest.trim().to_string();
    }
    trimmed.to_string()
}

fn extract_from_query(query: &str, accepted_names: &[&str]) -> Option<String> {
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        if accepted_names.contains(&key.as_ref()) {
            return non_empty(&value);
        }
    }
    None
}

pub fn extract_token_from_text(input: &str, accepted_names: &[&str]) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.contains(';') {
        for pair in trimmed.split(';') {
            if let Some((name, value)) = pair.trim().split_once('=')
                && accepted_names.contains(&name.trim())
            {
                return non_empty(value);
            }
        }
        return None;
    }

    if let Some((_, query)) = trimmed.split_once('?') {
        let query_part = query.split('#').next().unwrap_or(query);
        if let Some(token) = extract_from_query(query_part, accepted_names) {
            return Some(token);
        }
    }

    if trimmed.contains('&')
        && let Some(token) = extract_from_query(trimmed, accepted_names)
    {
        return Some(token);
    }

    if let Some((name, value)) = trimmed.split_once('=')
        && accepted_names.contains(&name.trim())
    {
        return non_empty(value);
    }

    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("moosync://")
    {
        return None;
    }

    let cleaned = strip_auth_prefix(trimmed);
    non_empty(&cleaned)
}

pub fn extract_tokens_from_cookies(
    entries: &[(String, String)],
    fallback_uri: &str,
) -> Option<SoundcloudTokens> {
    let mut oauth_token: Option<String> = None;
    let mut refresh_token: Option<String> = None;

    for (key, value) in entries {
        let trimmed_key = key.trim();
        let trimmed_value = value.trim();
        if trimmed_value.is_empty() {
            continue;
        }
        if trimmed_key == OAUTH_TOKEN_KEY {
            oauth_token = Some(strip_auth_prefix(trimmed_value));
        } else if trimmed_key == OAUTH_REFRESH_TOKEN_KEY {
            refresh_token = Some(trimmed_value.to_string());
        }
    }

    if oauth_token.is_none() {
        oauth_token = extract_token_from_text(fallback_uri, &[OAUTH_TOKEN_KEY]);
    }
    if refresh_token.is_none() {
        refresh_token = extract_token_from_text(fallback_uri, &[OAUTH_REFRESH_TOKEN_KEY]);
    }

    let token = oauth_token.filter(|t| !t.is_empty())?;
    Some(SoundcloudTokens {
        oauth_token: token,
        refresh_token: refresh_token.filter(|t| !t.is_empty()),
    })
}

pub fn extract_jwt_client_id(token: &str) -> Option<String> {
    let cleaned = strip_auth_prefix(token);
    let mut parts = cleaned.split('.');
    let _header = parts.next()?;
    let payload_b64 = parts.next()?;
    let _sig = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    let decoded = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .or_else(|_| URL_SAFE.decode(payload_b64))
        .ok()?;
    let json: Value = serde_json::from_slice(&decoded).ok()?;
    json.get("client_id")
        .and_then(Value::as_str)
        .and_then(non_empty)
}

pub fn build_refresh_token_body(client_id: &str, refresh_token: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id.trim())
        .append_pair("grant_type", "refresh_token")
        .append_pair("refresh_token", refresh_token.trim())
        .finish()
}

pub fn build_auth_header(oauth_token: &str) -> String {
    format!("OAuth {}", strip_auth_prefix(oauth_token))
}
