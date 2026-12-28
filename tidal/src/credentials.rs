//! Dynamic TIDAL v1 OAuth 2.0 Device Code client credentials resolution.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

pub const PYTHON_TIDAL_SESSION_URL: &str =
    "https://raw.githubusercontent.com/EbbLabs/python-tidal/master/tidalapi/session.py";

const CLIENT_ID_PART_A: &str = "WmxneVNuaGtiVzUw";
const CLIENT_ID_PART_B: &str = "V2xkTE1HbDRWQT09";
const CLIENT_SECRET_PART_A: &str = "TVU1dU9VRm1SRUZxZUhKblNrWktZa3RPVjB4bFFY";
const CLIENT_SECRET_PART_B: &str = "bExSMVpIYlVsT2RWaFFVRXhJVmxoQmRuaEJaejA9";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthClientCredentials {
    pub client_id: String,
    pub client_secret: String,
}

impl OAuthClientCredentials {
    pub fn is_valid(&self) -> bool {
        !self.client_id.trim().is_empty() && !self.client_secret.trim().is_empty()
    }
}

fn decode_two_stage(part_a: &str, part_b: &str) -> String {
    let first = STANDARD.decode(part_a.trim()).unwrap_or_default();
    let second = STANDARD.decode(part_b.trim()).unwrap_or_default();
    let mut combined = first;
    combined.extend_from_slice(&second);
    let decoded = STANDARD.decode(combined).unwrap_or_default();
    String::from_utf8(decoded).unwrap_or_default()
}

pub fn bundled_credentials() -> OAuthClientCredentials {
    OAuthClientCredentials {
        client_id: decode_two_stage(CLIENT_ID_PART_A, CLIENT_ID_PART_B),
        client_secret: decode_two_stage(CLIENT_SECRET_PART_A, CLIENT_SECRET_PART_B),
    }
}

pub fn parse_python_tidal_session(source: &str) -> Option<OAuthClientCredentials> {
    let client_id = extract_decoded_assignment(source, "self.client_id")?;
    let client_secret = extract_decoded_assignment(source, "self.client_secret")?;
    let creds = OAuthClientCredentials {
        client_id,
        client_secret,
    };
    creds.is_valid().then_some(creds)
}

fn extract_decoded_assignment(source: &str, field: &str) -> Option<String> {
    let marker = format!("{field} = base64.b64decode(");
    let start_idx = source.find(&marker)?;
    let expr_start = start_idx + marker.len();
    let inner = take_balanced_parens(&source[expr_start..])?;
    let literals = extract_byte_literals(inner);
    if literals.is_empty() {
        return None;
    }

    let raw_bytes = if inner.contains("base64.b64decode(") {
        let mut combined = Vec::new();
        for lit in literals {
            let decoded = STANDARD.decode(lit.as_bytes()).ok()?;
            combined.extend_from_slice(&decoded);
        }
        combined
    } else {
        literals.concat().into_bytes()
    };

    let decoded = STANDARD.decode(raw_bytes).ok()?;
    let value = String::from_utf8(decoded).ok()?;
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn take_balanced_parens(input: &str) -> Option<&str> {
    let mut depth = 1usize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in input.char_indices() {
        if let Some(quote) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == quote {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&input[..idx]);
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_byte_literals(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        let ch = bytes[i];
        let next = bytes[i + 1];
        if ch == b'b' && (next == b'"' || next == b'\'') {
            let quote = next;
            let start = i + 2;
            let mut j = start;
            while j < bytes.len() && bytes[j] != quote {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if j < bytes.len() {
                if let Ok(s) = std::str::from_utf8(&bytes[start..j]) {
                    out.push(s.to_string());
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}
