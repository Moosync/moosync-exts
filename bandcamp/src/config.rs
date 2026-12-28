//! Bandcamp preference registration and secure cookie storage helpers.

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{get_preference, get_secure, register_user_preference, set_secure},
    error,
    extensions_proto::struct_proto::google::protobuf::{
        Struct as ProtoStruct, Value as ProtoValue, value::Kind,
    },
    types::{
        GetPreferenceRequest, GetSecureRequest, PreferenceData, PreferenceItem, PreferenceType,
        PreferenceValue, RegisterUserPreferenceRequest, SetSecureRequest, preference_value,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value as JsonValue};

use crate::url_parser::extract_identity_cookie;

pub const ACCOUNT_ID: &str = "bandcamp";
pub const ACCOUNT_NAME: &str = "Bandcamp";
pub const ACCOUNT_COLOR: &str = "#1DA0C3";
pub const BANDCAMP_ORIGIN: &str = "https://bandcamp.com";
pub const BANDCAMP_LOGIN_URL: &str = "https://bandcamp.com/login";
pub const BANDCAMP_OAUTH_ROUTE: &str = "bandcamp";
pub const IDENTITY_COOKIE_NAME: &str = "identity";

pub const PREF_IDENTITY_COOKIE: &str = "bandcamp_identity_cookie";
pub const PREF_CROSS_PROVIDER_METADATA: &str = "bandcamp_cross_provider_metadata";
pub const PREF_FALLBACK_PLAYBACK: &str = "bandcamp_fallback_playback";

pub fn is_pref_key(key: &str, name: &str) -> bool {
    key == name
        || key
            .strip_suffix(name)
            .is_some_and(|prefix| prefix.ends_with(':'))
}

pub fn register_prefs() -> MoosyncResult<()> {
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                id: PREF_IDENTITY_COOKIE.into(),
                title: "Identity Cookie".into(),
                subtitle: "Optional Bandcamp identity cookie for manual login fallback".into(),
                ..Default::default()
            },
            toggle_pref(
                PREF_CROSS_PROVIDER_METADATA,
                "Cross-Provider Cover Art & Lyrics",
                "Allow Bandcamp to supply cover art and artist lyrics for non-Bandcamp songs",
                true,
            ),
            toggle_pref(
                PREF_FALLBACK_PLAYBACK,
                "Fallback Playback",
                "Allow Bandcamp to resolve playback for non-Bandcamp songs by matching title and artist",
                false,
            ),
        ],
    })?;
    Ok(())
}

pub fn load_identity_cookie() -> Option<String> {
    if let Ok(resp) = get_secure(GetSecureRequest {
        data: Some(PreferenceData {
            key: PREF_IDENTITY_COOKIE.into(),
            value: None,
        }),
    }) && let Some(raw) = resp
        .data
        .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
        .and_then(|s| extract_identity_cookie(&s))
    {
        return Some(raw);
    }
    None
}

pub fn save_identity_cookie(cookie: Option<&str>) -> MoosyncResult<()> {
    let value = cookie.map(|token| ProtoValue {
        kind: Some(Kind::StringValue(token.to_string())),
    });
    set_secure(SetSecureRequest {
        data: Some(PreferenceData {
            key: PREF_IDENTITY_COOKIE.into(),
            value,
        }),
    })?;
    Ok(())
}

pub fn clear_identity_cookie() {
    if let Err(err) = save_identity_cookie(None) {
        error!("Failed to clear Bandcamp identity cookie: {err}");
    }
}

pub fn cross_provider_metadata_enabled() -> bool {
    get_bool_pref(PREF_CROSS_PROVIDER_METADATA, true)
}

pub fn fallback_playback_enabled() -> bool {
    get_bool_pref(PREF_FALLBACK_PLAYBACK, false)
}

fn get_bool_pref(key: &str, default: bool) -> bool {
    let Ok(resp) = get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: key.into(),
            value: None,
        }),
    }) else {
        return default;
    };
    resp.data
        .and_then(|d| cast_prefdata::<bool>(d).ok().flatten())
        .unwrap_or(default)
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

pub fn google_value_to_serde(value: ProtoValue) -> JsonValue {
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
            google_struct_to_serde(s)
        }
        Some(Kind::ListValue(list)) => {
            JsonValue::Array(list.values.into_iter().map(google_value_to_serde).collect())
        }
    }
}

pub fn google_struct_to_serde(proto: ProtoStruct) -> JsonValue {
    let mut map = Map::new();
    for (key, value) in proto.fields {
        map.insert(key, google_value_to_serde(value));
    }
    JsonValue::Object(map)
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
