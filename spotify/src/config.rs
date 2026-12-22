use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{get_preference, get_secure, register_user_preference, set_secure},
    error,
    extensions_proto::struct_proto::google::protobuf::{
        ListValue, Struct as ProtoStruct, Value as ProtoValue, value::Kind,
    },
    types::{
        GetPreferenceRequest, GetSecureRequest, PreferenceData, PreferenceItem, PreferenceOption,
        PreferenceType, PreferenceValue, RegisterUserPreferenceRequest, SetSecureRequest,
        preference_value,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value as JsonValue};

use crate::official_api::{SpotifyConfig, TokenHolder};
use crate::soloist::SoloistAudioQuality;

pub const PREF_CLIENT_ID: &str = "client_id";
pub const PREF_CLIENT_SECRET: &str = "client_secret";
pub const PREF_SOLOIST_API_KEY: &str = "soloist_api_key";
pub const PREF_SOLOIST_WS_PORT: &str = "soloist_ws_port";
pub const PREF_SOLOIST_AUDIO_QUALITY: &str = "soloist_audio_quality";
pub const PREF_TOKENS: &str = "tokens";
pub const DEFAULT_SOLOIST_PORT: u16 = 9090;

const REDIRECT_URI: &str = "https://moosync.app/spotify";
const SPOTIFY_SCOPES: &[&str] = &[
    "playlist-read-private",
    "user-top-read",
    "user-library-read",
    "user-read-private",
];

pub fn register_prefs(status_item: PreferenceItem) -> MoosyncResult<()> {
    let default_port = DEFAULT_SOLOIST_PORT.to_string();
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            status_item,
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Client ID".into(),
                id: PREF_CLIENT_ID.into(),
                subtitle: "Client ID for Spotify".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Client Secret".into(),
                id: PREF_CLIENT_SECRET.into(),
                subtitle: "Client Secret for Spotify".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Soloist API Key".into(),
                id: PREF_SOLOIST_API_KEY.into(),
                subtitle: "Spotify Soloist API Key for playback".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Soloist WebSocket Port".into(),
                id: PREF_SOLOIST_WS_PORT.into(),
                subtitle: format!("WebSocket port for Spotify Soloist (default: {DEFAULT_SOLOIST_PORT})"),
                value: Some(PreferenceValue {
                    value: Some(preference_value::Value::StringValue(default_port.clone())),
                }),
                default: Some(PreferenceValue {
                    value: Some(preference_value::Value::StringValue(default_port)),
                }),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::DropdownGroup as i32,
                title: "Soloist Audio Quality".into(),
                id: PREF_SOLOIST_AUDIO_QUALITY.into(),
                subtitle: "Audio streaming quality for Spotify Soloist (applied on next restart or track)".into(),
                options: SoloistAudioQuality::ALL
                    .iter()
                    .map(|quality| PreferenceOption {
                        id: quality.as_str().into(),
                        label: quality.label().into(),
                    })
                    .collect(),
                value: Some(PreferenceValue {
                    value: Some(preference_value::Value::StringValue(
                        SoloistAudioQuality::Default.as_str().into(),
                    )),
                }),
                default: Some(PreferenceValue {
                    value: Some(preference_value::Value::StringValue(
                        SoloistAudioQuality::Default.as_str().into(),
                    )),
                }),
                ..Default::default()
            },
        ],
    })?;
    Ok(())
}

pub fn is_pref_key(key: &str, name: &str) -> bool {
    key == name
        || key
            .strip_suffix(name)
            .is_some_and(|prefix| prefix.ends_with(':'))
}

fn get_secure_or_pref(key: &str) -> MoosyncResult<Option<String>> {
    let resp_secure = get_secure(GetSecureRequest {
        data: Some(PreferenceData {
            key: key.into(),
            ..Default::default()
        }),
    })?;
    if let Some(val) = resp_secure
        .data
        .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
        && !val.is_empty()
    {
        return Ok(Some(val));
    }
    let resp_pref = get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: key.into(),
            ..Default::default()
        }),
    })?;
    Ok(resp_pref
        .data
        .and_then(|d| cast_prefdata::<String>(d).ok().flatten()))
}

pub fn load_spotify_config() -> MoosyncResult<SpotifyConfig> {
    let client_secret = get_secure_or_pref(PREF_CLIENT_SECRET)?;
    let client_id = get_secure_or_pref(PREF_CLIENT_ID)?;

    if let (Some(client_secret), Some(client_id)) = (client_secret, client_id) {
        return Ok(SpotifyConfig {
            client_secret,
            client_id,
            redirect_uri: REDIRECT_URI,
            scopes: SPOTIFY_SCOPES.to_vec(),
        });
    }

    Err("Config not found".into())
}

pub fn load_tokens() -> MoosyncResult<Option<TokenHolder>> {
    let resp = get_secure(GetSecureRequest {
        data: Some(PreferenceData {
            key: PREF_TOKENS.into(),
            ..Default::default()
        }),
    })?;
    Ok(resp.data.and_then(|d| cast_prefdata(d).ok().flatten()))
}

pub fn save_tokens(tokens: Option<TokenHolder>) {
    let value = tokens.map(|t| serde_to_google_value(serde_json::to_value(t).unwrap()));
    if let Err(err) = set_secure(SetSecureRequest {
        data: Some(PreferenceData {
            key: PREF_TOKENS.into(),
            value,
            ..Default::default()
        }),
    }) {
        error!("Failed to set tokens in secure storage: {}", err);
    }
}

pub fn clear_tokens() {
    if let Err(err) = set_secure(SetSecureRequest {
        data: Some(PreferenceData {
            key: PREF_TOKENS.into(),
            value: None,
            ..Default::default()
        }),
    }) {
        error!("Failed to clear tokens from secure storage: {}", err);
    }
}

pub fn load_soloist_api_key() -> String {
    if let Ok(resp) = get_secure(GetSecureRequest {
        data: Some(PreferenceData {
            key: PREF_SOLOIST_API_KEY.into(),
            ..Default::default()
        }),
    }) && let Some(key) = resp
        .data
        .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
        && !key.is_empty()
    {
        return key;
    }

    get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: PREF_SOLOIST_API_KEY.into(),
            ..Default::default()
        }),
    })
    .ok()
    .and_then(|r| r.data)
    .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
    .unwrap_or_default()
}

pub fn load_soloist_port() -> u16 {
    get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: PREF_SOLOIST_WS_PORT.into(),
            ..Default::default()
        }),
    })
    .ok()
    .and_then(|r| r.data)
    .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
    .and_then(|s| s.parse::<u16>().ok())
    .unwrap_or(DEFAULT_SOLOIST_PORT)
}

pub fn load_soloist_audio_quality() -> SoloistAudioQuality {
    get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: PREF_SOLOIST_AUDIO_QUALITY.into(),
            ..Default::default()
        }),
    })
    .ok()
    .and_then(|r| r.data)
    .and_then(|d| cast_prefdata::<String>(d).ok().flatten())
    .map(|value| SoloistAudioQuality::from_str_or_default(&value))
    .unwrap_or_default()
}

fn cast_prefdata<T: DeserializeOwned>(prefs: PreferenceData) -> MoosyncResult<Option<T>> {
    let value = prefs
        .value
        .map(google_value_to_serde)
        .unwrap_or(JsonValue::Null);
    serde_json::from_value(value).map_err(|e| MoosyncError::String(e.to_string()))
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
            google_struct_to_serde(s)
        }
        Some(Kind::ListValue(list)) => {
            JsonValue::Array(list.values.into_iter().map(google_value_to_serde).collect())
        }
    }
}

fn google_struct_to_serde(proto: ProtoStruct) -> JsonValue {
    let mut map = Map::new();
    for (k, v) in proto.fields {
        map.insert(k, google_value_to_serde(v));
    }
    JsonValue::Object(map)
}

fn serde_to_google_value(value: JsonValue) -> ProtoValue {
    let kind = match value {
        JsonValue::Null => Some(Kind::NullValue(0)),
        JsonValue::Bool(b) => Some(Kind::BoolValue(b)),
        JsonValue::Number(n) => Some(Kind::NumberValue(n.as_f64().unwrap_or(0.0))),
        JsonValue::String(s) => Some(Kind::StringValue(s)),
        JsonValue::Array(items) => Some(Kind::ListValue(ListValue {
            values: items.into_iter().map(serde_to_google_value).collect(),
        })),
        JsonValue::Object(map) => Some(Kind::StructValue(serde_to_google_struct(map))),
    };

    ProtoValue { kind }
}

fn serde_to_google_struct(map: Map<String, JsonValue>) -> ProtoStruct {
    let fields = map
        .into_iter()
        .map(|(k, v)| (k, serde_to_google_value(v)))
        .collect();
    ProtoStruct { fields }
}
