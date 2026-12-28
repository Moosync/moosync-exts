//! TIDAL v1 Device Code configuration, secure session storage, and user preferences.

use base64::{Engine, engine::general_purpose::STANDARD};
use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{get_preference, get_secure, register_user_preference, set_secure},
    error,
    extensions_proto::struct_proto::google::protobuf::{
        Value as ProtoValue, value::Kind,
    },
    types::{
        GetPreferenceRequest, GetSecureRequest, PreferenceData, PreferenceItem, PreferenceOption,
        PreferenceType, PreferenceValue, RegisterUserPreferenceRequest, SetSecureRequest,
        preference_value,
    },
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Number, Value as JsonValue};
use tidalrs::{AudioQuality, Authz};

pub const ACCOUNT_ID: &str = "tidal";
pub const ACCOUNT_NAME: &str = "TIDAL";
pub const ACCOUNT_COLOR: &str = "#000000";
pub const TIDAL_OAUTH_ROUTE: &str = "tidal";

const CLIENT_ID_PART_A: &str = "WmxneVNuaGtiVzUw";
const CLIENT_ID_PART_B: &str = "V2xkTE1HbDRWQT09";
const CLIENT_SECRET_PART_A: &str = "TVU1dU9VRm1SRUZxZUhKblNrWktZa3RPVjB4bFFY";
const CLIENT_SECRET_PART_B: &str = "bExSMVpIYlVsT2RWaFFVRXhJVmxoQmRuaEJaejA9";

const SECURE_SESSION_KEY: &str = "tidal_session";
const SECURE_DEVICE_CODE_KEY: &str = "tidal_pending_device_code";

pub const PREF_AUDIO_QUALITY: &str = "tidal_audio_quality";
pub const PREF_CROSS_PROVIDER_METADATA: &str = "tidal_cross_provider_metadata";
pub const PREF_FALLBACK_PLAYBACK: &str = "tidal_fallback_playback";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSession {
    pub authz: Authz,
    pub username: Option<String>,
}

fn decode_two_stage(part_a: &str, part_b: &str) -> String {
    let first = STANDARD.decode(part_a).unwrap_or_default();
    let second = STANDARD.decode(part_b).unwrap_or_default();
    let mut combined = first;
    combined.extend_from_slice(&second);
    let decoded = STANDARD.decode(combined).unwrap_or_default();
    String::from_utf8(decoded).unwrap_or_default()
}

pub fn device_client_id() -> String {
    decode_two_stage(CLIENT_ID_PART_A, CLIENT_ID_PART_B)
}

pub fn device_client_secret() -> String {
    decode_two_stage(CLIENT_SECRET_PART_A, CLIENT_SECRET_PART_B)
}

pub fn register_prefs() -> MoosyncResult<()> {
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            dropdown_pref(
                PREF_AUDIO_QUALITY,
                "Audio Quality",
                "Preferred TIDAL streaming quality tier",
                "LOSSLESS",
                &[
                    ("HI_RES_LOSSLESS", "Hi-Res Lossless (FLAC up to 24-bit/192kHz DASH)"),
                    ("LOSSLESS", "Lossless (FLAC 16-bit/44.1kHz)"),
                    ("HIGH", "High (AAC 320 kbps)"),
                    ("LOW", "Low (AAC 96 kbps)"),
                ],
            ),
            toggle_pref(
                PREF_CROSS_PROVIDER_METADATA,
                "Cross-Provider Cover Art & Lyrics",
                "Allow TIDAL to supply cover art and synced lyrics for non-TIDAL songs",
                true,
            ),
            toggle_pref(
                PREF_FALLBACK_PLAYBACK,
                "Fallback Playback",
                "Allow TIDAL to resolve playback for non-TIDAL songs by matching title and artist",
                false,
            ),
        ],
    })?;
    Ok(())
}

pub fn load_audio_quality() -> AudioQuality {
    let raw = get_typed_pref::<String>(PREF_AUDIO_QUALITY).unwrap_or_else(|| "LOSSLESS".into());
    match raw.trim().to_ascii_uppercase().as_str() {
        "HI_RES_LOSSLESS" => AudioQuality::HiResLossless,
        "HIGH" => AudioQuality::High,
        "LOW" => AudioQuality::Low,
        _ => AudioQuality::Lossless,
    }
}

pub fn audio_quality_label(quality: AudioQuality) -> &'static str {
    match quality {
        AudioQuality::HiResLossless => "HI_RES_LOSSLESS",
        AudioQuality::Lossless => "LOSSLESS",
        AudioQuality::High => "HIGH",
        AudioQuality::Low => "LOW",
    }
}

pub fn cross_provider_metadata_enabled() -> bool {
    get_typed_pref::<bool>(PREF_CROSS_PROVIDER_METADATA).unwrap_or(true)
}

pub fn fallback_playback_enabled() -> bool {
    get_typed_pref::<bool>(PREF_FALLBACK_PLAYBACK).unwrap_or(false)
}

pub fn load_session() -> Option<StoredSession> {
    let resp = get_secure(GetSecureRequest {
        data: Some(PreferenceData {
            key: SECURE_SESSION_KEY.into(),
            value: None,
        }),
    })
    .ok()?;
    let json = resp
        .data
        .and_then(|d| cast_prefdata::<String>(d).ok().flatten())?;
    serde_json::from_str(&json).ok()
}

pub fn save_session(session: Option<&StoredSession>) {
    let value = session.and_then(|s| serde_json::to_string(s).ok()).map(|raw| {
        ProtoValue {
            kind: Some(Kind::StringValue(raw)),
        }
    });
    if let Err(err) = set_secure(SetSecureRequest {
        data: Some(PreferenceData {
            key: SECURE_SESSION_KEY.into(),
            value,
        }),
    }) {
        error!("Failed to persist TIDAL session: {err}");
    }
}

pub fn load_pending_device_code() -> Option<String> {
    let resp = get_secure(GetSecureRequest {
        data: Some(PreferenceData {
            key: SECURE_DEVICE_CODE_KEY.into(),
            value: None,
        }),
    })
    .ok()?;
    resp.data
        .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
        .filter(|s| !s.trim().is_empty())
}

pub fn save_pending_device_code(device_code: Option<&str>) {
    let value = device_code.map(|code| ProtoValue {
        kind: Some(Kind::StringValue(code.to_string())),
    });
    if let Err(err) = set_secure(SetSecureRequest {
        data: Some(PreferenceData {
            key: SECURE_DEVICE_CODE_KEY.into(),
            value,
        }),
    }) {
        error!("Failed to persist pending TIDAL device code: {err}");
    }
}

fn toggle_pref(id: &str, title: &str, subtitle: &str, default: bool) -> PreferenceItem {
    let val = PreferenceValue {
        value: Some(preference_value::Value::BoolValue(default)),
    };
    PreferenceItem {
        pref_type: PreferenceType::ToggleGroup as i32,
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        default: Some(val.clone()),
        value: Some(val),
        ..Default::default()
    }
}

fn dropdown_pref(
    id: &str,
    title: &str,
    subtitle: &str,
    default: &str,
    options: &[(&str, &str)],
) -> PreferenceItem {
    let val = PreferenceValue {
        value: Some(preference_value::Value::StringValue(default.into())),
    };
    PreferenceItem {
        pref_type: PreferenceType::DropdownGroup as i32,
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        default: Some(val.clone()),
        value: Some(val),
        options: options
            .iter()
            .map(|(opt_id, label)| PreferenceOption {
                id: (*opt_id).into(),
                label: (*label).into(),
            })
            .collect(),
        ..Default::default()
    }
}

fn get_typed_pref<T: DeserializeOwned>(key: &str) -> Option<T> {
    let resp = get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: key.into(),
            value: None,
        }),
    })
    .ok()?;
    resp.data
        .and_then(|data| cast_prefdata::<T>(data).ok().flatten())
}

fn google_value_to_serde(value: ProtoValue) -> JsonValue {
    match value.kind {
        Some(Kind::NullValue(_)) | None => JsonValue::Null,
        Some(Kind::NumberValue(n)) => {
            if n.fract() == 0.0 && n >= (i64::MIN as f64) && n <= (i64::MAX as f64) {
                JsonValue::Number(Number::from(n as i64))
            } else {
                JsonValue::Number(Number::from_f64(n).unwrap_or_else(|| Number::from(0)))
            }
        }
        Some(Kind::StringValue(s)) => JsonValue::String(s),
        Some(Kind::BoolValue(b)) => JsonValue::Bool(b),
        Some(Kind::StructValue(s)) => {
            if s.fields.len() == 1 {
                for wrapper_key in ["stringValue", "numberValue", "boolValue"] {
                    if let Some(inner) = s.fields.get(wrapper_key) {
                        return google_value_to_serde(inner.clone());
                    }
                }
            }
            let mut map = Map::new();
            for (k, v) in s.fields {
                map.insert(k, google_value_to_serde(v));
            }
            JsonValue::Object(map)
        }
        Some(Kind::ListValue(list)) => {
            JsonValue::Array(list.values.into_iter().map(google_value_to_serde).collect())
        }
    }
}

fn cast_prefdata<T: DeserializeOwned>(prefs: PreferenceData) -> MoosyncResult<Option<T>> {
    let value = prefs
        .value
        .map(google_value_to_serde)
        .unwrap_or(JsonValue::Null);
    if value.is_null() {
        return Ok(None);
    }
    serde_json::from_value(value).map_err(|e| MoosyncError::String(e.to_string()))
}
