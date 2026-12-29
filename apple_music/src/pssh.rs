use base64::{Engine, engine::general_purpose::STANDARD};

const WIDEVINE_SYSTEM_ID: [u8; 16] = [
    0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21, 0xed,
];

fn is_valid_pssh_box(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[4..8] != b"pssh" {
        return false;
    }
    let declared_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    declared_size >= 12 && declared_size <= bytes.len()
}

/// Decodes a Widevine HLS key URI into a complete ISO BMFF `pssh` box.
pub fn wrap_pssh_box_from_uri(uri: &str) -> Result<Vec<u8>, String> {
    let trimmed = uri.trim();
    let b64_part = match trimmed.split_once(',') {
        Some((prefix, payload)) if prefix.starts_with("data:") => payload,
        _ => trimmed,
    };
    let cleaned: String = b64_part.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = STANDARD
        .decode(cleaned)
        .map_err(|err| format!("Invalid base64 Widevine PSSH URI: {err}"))?;
    if is_valid_pssh_box(&decoded) {
        return Ok(decoded);
    }
    if decoded.len() == 16 {
        let mut box_bytes = [0u8; 52];
        box_bytes[0..4].copy_from_slice(&52u32.to_be_bytes());
        box_bytes[4..8].copy_from_slice(b"pssh");
        box_bytes[8..12].copy_from_slice(&0u32.to_be_bytes());
        box_bytes[12..28].copy_from_slice(&WIDEVINE_SYSTEM_ID);
        box_bytes[28..32].copy_from_slice(&20u32.to_be_bytes());
        box_bytes[32..36].copy_from_slice(&[0x08, 0x01, 0x12, 0x10]);
        box_bytes[36..52].copy_from_slice(&decoded);
        return Ok(box_bytes.to_vec());
    }
    Err(format!(
        "Unsupported Widevine PSSH payload length: {} bytes",
        decoded.len()
    ))
}
