use std::fs;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use url::Url;
use widevine::{Cdm, CdmLicenseRequest, Device, KeyType, LicenseType, Pssh};

pub const WVD_PREF_KEY: &str = "wvd_file";
pub const WVD_GUEST_PATH: &str = "/cache/pref_files/wvd_file";

pub const WIDEVINE_SYSTEM_ID_URN: &str = "urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed";

const WIDEVINE_SYSTEM_ID: [u8; 16] = [
    0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21, 0xed,
];

fn strip_whitespace(input: &str) -> String {
    input.chars().filter(|c| !c.is_whitespace()).collect()
}

fn decode_base64_flexible(input: &str) -> Result<Vec<u8>, String> {
    let cleaned = strip_whitespace(input);
    STANDARD
        .decode(&cleaned)
        .or_else(|_| STANDARD_NO_PAD.decode(&cleaned))
        .or_else(|_| URL_SAFE.decode(&cleaned))
        .or_else(|_| URL_SAFE_NO_PAD.decode(&cleaned))
        .map_err(|err| format!("Invalid base64 payload: {err}"))
}

pub fn load_widevine_device_from_bytes(bytes: &[u8]) -> Result<Device, String> {
    Device::read_wvd(bytes).map_err(|err| format!("Failed to parse Widevine device: {err}"))
}

pub fn load_widevine_device_from_path(path: &Path) -> Result<Option<Device>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path)
        .map_err(|err| format!("Failed to read Widevine device file {path:?}: {err}"))?;
    if bytes.is_empty() {
        return Ok(None);
    }
    load_widevine_device_from_bytes(&bytes).map(Some)
}

fn parse_hls_attributes(attr_list: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = attr_list.as_bytes();
    let mut idx = 0;

    while idx < bytes.len() {
        while idx < bytes.len() && (bytes[idx] == b',' || bytes[idx].is_ascii_whitespace()) {
            idx += 1;
        }
        let key_start = idx;
        while idx < bytes.len() && bytes[idx] != b'=' && bytes[idx] != b',' {
            idx += 1;
        }
        if idx >= bytes.len() || bytes[idx] != b'=' {
            continue;
        }
        let key = attr_list[key_start..idx].trim().to_ascii_uppercase();
        idx += 1;

        let value = if idx < bytes.len() && bytes[idx] == b'"' {
            idx += 1;
            let val_start = idx;
            while idx < bytes.len() && bytes[idx] != b'"' {
                idx += 1;
            }
            let val = attr_list[val_start..idx].to_string();
            if idx < bytes.len() {
                idx += 1;
            }
            val
        } else {
            let val_start = idx;
            while idx < bytes.len() && bytes[idx] != b',' {
                idx += 1;
            }
            attr_list[val_start..idx].trim().to_string()
        };

        if !key.is_empty() {
            attrs.push((key, value));
        }
    }

    attrs
}

fn attr_value<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

pub fn resolve_master_playlist_variant(master_url: &str, m3u8_text: &str) -> Option<String> {
    if !m3u8_text.contains("#EXT-X-STREAM-INF:") {
        return None;
    }
    let base_url = Url::parse(master_url).ok()?;
    let mut best: Option<(u64, String)> = None;
    let mut pending_bandwidth: Option<u64> = None;

    for raw_line in m3u8_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let attrs = parse_hls_attributes(rest);
            let bandwidth = attr_value(&attrs, "BANDWIDTH")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            pending_bandwidth = Some(bandwidth);
        } else if let Some(bandwidth) = pending_bandwidth.take()
            && !line.starts_with('#')
            && let Ok(joined) = base_url.join(line)
        {
            let replace = best
                .as_ref()
                .is_none_or(|(best_bw, _)| bandwidth > *best_bw);
            if replace {
                best = Some((bandwidth, joined.into()));
            }
        }
    }

    best.map(|(_, url)| url)
}

pub fn extract_widevine_pssh_uri(m3u8_text: &str) -> Option<String> {
    let mut fallback_data_uri: Option<String> = None;

    for raw_line in m3u8_text.lines() {
        let Some(rest) = raw_line.trim().strip_prefix("#EXT-X-KEY:") else {
            continue;
        };
        let attrs = parse_hls_attributes(rest);
        let Some(uri) = attr_value(&attrs, "URI").map(str::trim) else {
            continue;
        };
        if uri.is_empty() || uri.starts_with("skd://") {
            continue;
        }

        if let Some(keyformat) = attr_value(&attrs, "KEYFORMAT")
            && keyformat.eq_ignore_ascii_case(WIDEVINE_SYSTEM_ID_URN)
        {
            return Some(uri.to_string());
        }

        if fallback_data_uri.is_none()
            && let Some(method) = attr_value(&attrs, "METHOD")
            && (method.eq_ignore_ascii_case("SAMPLE-AES-CTR")
                || method.eq_ignore_ascii_case("ISO-23001-7"))
            && uri.starts_with("data:")
        {
            fallback_data_uri = Some(uri.to_string());
        }
    }

    fallback_data_uri
}

fn wrap_kid_in_widevine_pssh_box(kid: &[u8]) -> [u8; 52] {
    let mut box_bytes = [0u8; 52];
    box_bytes[0..4].copy_from_slice(&52u32.to_be_bytes());
    box_bytes[4..8].copy_from_slice(b"pssh");
    box_bytes[8..12].copy_from_slice(&0u32.to_be_bytes());
    box_bytes[12..28].copy_from_slice(&WIDEVINE_SYSTEM_ID);
    box_bytes[28..32].copy_from_slice(&20u32.to_be_bytes());
    box_bytes[32..36].copy_from_slice(&[0x08, 0x01, 0x12, 0x10]);
    box_bytes[36..52].copy_from_slice(kid);
    box_bytes
}

pub fn parse_pssh_from_uri(uri: &str) -> Result<Pssh, String> {
    let trimmed = uri.trim();
    let b64_part = match trimmed.split_once(',') {
        Some((prefix, payload)) if prefix.starts_with("data:") => payload,
        _ => trimmed,
    };
    let decoded = decode_base64_flexible(b64_part)?;
    if let Ok(pssh) = Pssh::from_bytes(&decoded) {
        return Ok(pssh);
    }
    if decoded.len() == 16 {
        let box_bytes = wrap_kid_in_widevine_pssh_box(&decoded);
        return Pssh::from_bytes(&box_bytes)
            .map_err(|err| format!("Failed to parse wrapped Widevine PSSH box: {err}"));
    }
    Err(format!(
        "Unsupported Widevine PSSH payload length: {} bytes",
        decoded.len()
    ))
}

pub struct WidevineChallengeSession {
    request: CdmLicenseRequest,
}

impl WidevineChallengeSession {
    pub fn begin_license_request(device: Device, pssh: Pssh) -> Result<(Vec<u8>, Self), String> {
        let cdm = Cdm::new(device);
        let session = cdm.open();
        let request = session
            .get_license_request(pssh, LicenseType::STREAMING)
            .map_err(|err| format!("Failed to build Widevine license request: {err}"))?;
        let challenge = request
            .challenge()
            .map_err(|err| format!("Failed to generate Widevine challenge: {err}"))?;
        Ok((challenge, Self { request }))
    }

    pub fn extract_content_key_hex(self, license_bytes: &[u8]) -> Result<String, String> {
        let keys = self
            .request
            .get_keys(license_bytes)
            .map_err(|err| format!("Failed to parse Widevine license response: {err}"))?;
        let key = keys
            .first_of_type(KeyType::CONTENT)
            .map_err(|err| format!("Widevine license missing CONTENT key: {err}"))?;
        Ok(hex::encode(&key.key))
    }
}

pub fn build_widevine_license_url(
    base_url: &str,
    license_auth_token: &str,
) -> Result<String, String> {
    let mut url = Url::parse(base_url).map_err(|err| format!("Invalid license URL: {err}"))?;
    url.query_pairs_mut()
        .append_pair("license_token", license_auth_token);
    Ok(url.into())
}
