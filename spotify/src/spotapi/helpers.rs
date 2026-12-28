use std::collections::HashMap;
use std::sync::LazyLock;

use hmac::{Hmac, Mac};
use regex::Regex;
use sha1::Sha1;

type HmacSha1 = Hmac<Sha1>;

static WEB_PLAYER_JS_URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https://[^"'\s]+/web-player\.[0-9a-f]+\.js"#).unwrap());
static TOTP_SECRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"secret\s*:\s*["']([^"']+)["']\s*,?\s*version\s*:\s*(\d+)"#).unwrap()
});
static QUERY_HASHES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""([^"]+)"\s*,\s*"(?:query|mutation)"\s*,\s*"([0-9a-f]{64})""#).unwrap()
});
static SEARCH_CHUNK_NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(\d+)\s*:\s*"(xpui-routes-search[^"]*)""#).unwrap());
static SEARCH_CHUNK_HASH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(\d+)\s*:\s*"([0-9a-f]{8,})""#).unwrap());

pub fn extract_web_player_js_url(html: &str) -> Option<String> {
    WEB_PLAYER_JS_URL_RE
        .find(html)
        .map(|m| m.as_str().to_string())
}

pub fn extract_totp_secret(js_bundle: &str) -> Option<(String, u32)> {
    TOTP_SECRET_RE
        .captures_iter(js_bundle)
        .filter_map(|cap| {
            let secret = cap.get(1)?.as_str().to_string();
            let version = cap.get(2)?.as_str().parse::<u32>().ok()?;
            Some((secret, version))
        })
        .max_by_key(|(_, version)| *version)
}

pub fn extract_query_hashes(js_bundle: &str) -> HashMap<String, String> {
    let mut hashes = HashMap::new();
    for cap in QUERY_HASHES_RE.captures_iter(js_bundle) {
        if let (Some(name), Some(hash)) = (cap.get(1), cap.get(2)) {
            hashes.insert(name.as_str().to_string(), hash.as_str().to_string());
        }
    }
    hashes
}

pub fn extract_search_chunk_url(js_bundle: &str) -> Option<String> {
    let cap = SEARCH_CHUNK_NAME_RE.captures(js_bundle)?;
    let chunk_id = cap.get(1)?.as_str();
    let chunk_name = cap.get(2)?.as_str();
    let chunk_hash = SEARCH_CHUNK_HASH_RE
        .captures_iter(js_bundle)
        .find(|c| c.get(1).is_some_and(|m| m.as_str() == chunk_id))
        .and_then(|c| c.get(2))?
        .as_str();
    Some(format!(
        "https://open.spotifycdn.com/cdn/build/web-player/{chunk_name}.{chunk_hash}.js"
    ))
}

pub fn decode_totp_secret(secret: &str) -> Vec<u8> {
    secret
        .bytes()
        .enumerate()
        .map(|(index, byte)| ((byte as usize) ^ ((index % 33) + 9)).to_string())
        .collect::<String>()
        .into_bytes()
}

pub fn generate_totp_at(secret_bytes: &[u8], timestamp_secs: u64) -> Result<String, String> {
    let counter = timestamp_secs / 30;
    let mut mac =
        HmacSha1::new_from_slice(secret_bytes).map_err(|e| format!("Invalid TOTP key: {e}"))?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    let bin_code = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    let otp = bin_code % 1_000_000;
    Ok(format!("{otp:06}"))
}
