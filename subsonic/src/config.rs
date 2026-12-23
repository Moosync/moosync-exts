//! Preference registration, credential loading, and protobuf value conversion.

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{get_preference, get_secure, register_user_preference, set_secure},
    error,
    extensions_proto::struct_proto::google::protobuf::{
        Struct as ProtoStruct, Value as ProtoValue, value::Kind,
    },
    types::{
        GetPreferenceRequest, GetSecureRequest, PreferenceData, PreferenceItem, PreferenceOption,
        PreferenceType, PreferenceValue, RegisterUserPreferenceRequest, SetSecureRequest,
        StatusDot, StatusDotColor, StatusDotList, preference_value,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value as JsonValue};

use crate::matching::normalize_server_url;

pub const ACCOUNT_ID: &str = "subsonic";
pub const ACCOUNT_NAME: &str = "Subsonic";
pub const ACCOUNT_COLOR: &str = "#2F7ED8";
pub const CLIENT_NAME: &str = "Moosync";

pub const PREF_STATUS: &str = "subsonic_status";
pub const PREF_SERVER_URL: &str = "subsonic_server_url";
pub const PREF_API_KEY: &str = "subsonic_api_key";
pub const PREF_USERNAME: &str = "subsonic_username";
pub const PREF_PASSWORD: &str = "subsonic_password";
pub const PREF_LEGACY_AUTH: &str = "subsonic_legacy_auth";
pub const PREF_TRANSCODE_FORMAT: &str = "subsonic_transcode_format";
pub const PREF_MAX_BITRATE: &str = "subsonic_max_bitrate";
pub const PREF_SCROBBLE_ENABLED: &str = "subsonic_scrobble_enabled";
pub const PREF_SHOW_VIRTUAL_PLAYLISTS: &str = "subsonic_show_virtual_playlists";

const AUTH_PREF_KEYS: &[&str] = &[
    PREF_SERVER_URL,
    PREF_API_KEY,
    PREF_USERNAME,
    PREF_PASSWORD,
    PREF_LEGACY_AUTH,
];

const BEHAVIOR_PREF_KEYS: &[&str] = &[
    PREF_TRANSCODE_FORMAT,
    PREF_MAX_BITRATE,
    PREF_SCROBBLE_ENABLED,
    PREF_SHOW_VIRTUAL_PLAYLISTS,
];

pub const MISSING_CONFIG_INSTRUCTIONS: &str = "Open Settings -> Extensions -> Subsonic and configure your Server URL along with either an OpenSubsonic API Key or Username + Password.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthMode {
    ApiKey(String),
    Token { username: String, password: String },
    Plain { username: String, password: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorSettings {
    pub transcode_format: Option<String>,
    pub max_bitrate: Option<u32>,
    pub scrobble_enabled: bool,
    pub show_virtual_playlists: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubsonicConfig {
    pub server_url: String,
    pub auth: AuthMode,
    pub behavior: BehaviorSettings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    Unconfigured(String),
    Connected(String),
    Error(String),
}

/// Returns `true` when `key` equals `name` or ends with `:<name>`.
pub fn is_pref_key(key: &str, name: &str) -> bool {
    key == name
        || key
            .strip_suffix(name)
            .is_some_and(|prefix| prefix.ends_with(':'))
}

/// Returns `true` if modifying `key` requires reconnecting to the Subsonic server.
pub fn is_auth_pref_key(key: &str) -> bool {
    AUTH_PREF_KEYS.iter().any(|name| is_pref_key(key, name))
}

/// Returns `true` if modifying `key` updates streaming, scrobble, or virtual playlist behavior.
pub fn is_behavior_pref_key(key: &str) -> bool {
    BEHAVIOR_PREF_KEYS.iter().any(|name| is_pref_key(key, name))
}

/// Builds the live connection `StatusGroup` preference item for the given `status`.
pub fn status_preference_item(status: &ConnectionStatus) -> PreferenceItem {
    let (title, subtitle, color) = match status {
        ConnectionStatus::Unconfigured(msg) => ("Not configured", msg.clone(), StatusDotColor::Off),
        ConnectionStatus::Connected(msg) => ("Connected", msg.clone(), StatusDotColor::Info),
        ConnectionStatus::Error(msg) => ("Connection error", msg.clone(), StatusDotColor::Error),
    };

    PreferenceItem {
        id: PREF_STATUS.into(),
        pref_type: PreferenceType::StatusGroup as i32,
        title: "Subsonic Server Status".into(),
        subtitle: subtitle.clone(),
        value: Some(PreferenceValue {
            value: Some(preference_value::Value::StatusList(StatusDotList {
                values: vec![StatusDot {
                    title: title.into(),
                    subtitle,
                    color: color as i32,
                }],
            })),
        }),
        ..Default::default()
    }
}

/// Registers all Subsonic settings fields and the initial `status_item` with Moosync.
pub fn register_prefs(status_item: PreferenceItem) -> MoosyncResult<()> {
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            status_item,
            text_pref(
                PREF_SERVER_URL,
                "Server URL",
                "Base URL of your Subsonic or OpenSubsonic server",
                Some("https://music.example.com"),
            ),
            text_pref(
                PREF_API_KEY,
                "OpenSubsonic API Key",
                "Optional OpenSubsonic API key (overrides username/password if set)",
                None,
            ),
            text_pref(
                PREF_USERNAME,
                "Username",
                "Username for your Subsonic account",
                None,
            ),
            text_pref(
                PREF_PASSWORD,
                "Password",
                "Password for your Subsonic account",
                None,
            ),
            toggle_pref(
                PREF_LEGACY_AUTH,
                "Legacy Authentication",
                "Use hex-encoded password auth (p=enc:...) for older servers or LDAP",
                false,
            ),
            dropdown_pref(
                PREF_TRANSCODE_FORMAT,
                "Transcode Format",
                "Requested audio format for streaming playback",
                "raw",
                &[
                    ("raw", "Original (No transcoding)"),
                    ("opus", "Opus"),
                    ("mp3", "MP3"),
                    ("aac", "AAC"),
                    ("flac", "FLAC"),
                ],
            ),
            dropdown_pref(
                PREF_MAX_BITRATE,
                "Max Bitrate",
                "Maximum streaming bitrate in kbps (0 = unlimited / original)",
                "0",
                &[
                    ("0", "Unlimited (Original)"),
                    ("128", "128 kbps"),
                    ("192", "192 kbps"),
                    ("256", "256 kbps"),
                    ("320", "320 kbps"),
                ],
            ),
            toggle_pref(
                PREF_SCROBBLE_ENABLED,
                "Scrobble & Now Playing",
                "Report currently playing tracks and scrobbles to your Subsonic server",
                true,
            ),
            toggle_pref(
                PREF_SHOW_VIRTUAL_PLAYLISTS,
                "Show Virtual Smart Playlists",
                "Include All Songs, Starred, Recently Added, Most Played, Recently Played, Highest Rated, and Random Mix",
                true,
            ),
        ],
    })?;
    Ok(())
}

/// Loads the complete Subsonic configuration, returning `Ok(None)` when credentials are missing.
pub fn load_config() -> MoosyncResult<Option<SubsonicConfig>> {
    let raw_url = get_trimmed_string_pref(PREF_SERVER_URL).unwrap_or_default();
    let server_url = normalize_server_url(&raw_url);
    if server_url.is_empty() {
        return Ok(None);
    }

    let api_key = get_secure_or_pref(PREF_API_KEY).unwrap_or_default();
    let auth = if !api_key.is_empty() {
        AuthMode::ApiKey(api_key)
    } else {
        let username = get_trimmed_string_pref(PREF_USERNAME).unwrap_or_default();
        let password = get_secure_or_pref(PREF_PASSWORD).unwrap_or_default();
        if username.is_empty() || password.is_empty() {
            return Ok(None);
        }
        if get_typed_pref::<bool>(PREF_LEGACY_AUTH).unwrap_or(false) {
            AuthMode::Plain { username, password }
        } else {
            AuthMode::Token { username, password }
        }
    };

    Ok(Some(SubsonicConfig {
        server_url,
        auth,
        behavior: load_behavior_settings(),
    }))
}

/// Loads streaming transcode, scrobble, and virtual playlist settings from preferences.
pub fn load_behavior_settings() -> BehaviorSettings {
    let transcode_raw =
        get_trimmed_string_pref(PREF_TRANSCODE_FORMAT).unwrap_or_else(|| "raw".into());
    let transcode_format = match transcode_raw.to_lowercase().as_str() {
        "" | "raw" => None,
        other => Some(other.to_owned()),
    };
    let max_bitrate = get_trimmed_string_pref(PREF_MAX_BITRATE)
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|rate| *rate > 0);
    let scrobble_enabled = get_typed_pref::<bool>(PREF_SCROBBLE_ENABLED).unwrap_or(true);
    let show_virtual_playlists =
        get_typed_pref::<bool>(PREF_SHOW_VIRTUAL_PLAYLISTS).unwrap_or(true);
    BehaviorSettings {
        transcode_format,
        max_bitrate,
        scrobble_enabled,
        show_virtual_playlists,
    }
}

/// Clears stored Subsonic password and API key from Moosync's secure store.
pub fn clear_credentials() {
    for key in [PREF_PASSWORD, PREF_API_KEY] {
        if let Err(err) = set_secure(SetSecureRequest {
            data: Some(PreferenceData {
                key: key.into(),
                value: None,
            }),
        }) {
            error!("Failed to clear {key} from secure storage: {err}");
        }
    }
}

/// Converts a protobuf `Value` into a `serde_json::Value`, unwrapping typed wrapper structs.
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

/// Converts a protobuf `Struct` into a JSON object value.
pub fn google_struct_to_serde(proto: ProtoStruct) -> JsonValue {
    let mut map = Map::new();
    for (key, value) in proto.fields {
        map.insert(key, google_value_to_serde(value));
    }
    JsonValue::Object(map)
}

/// Constructs a text input preference definition.
fn text_pref(id: &str, title: &str, subtitle: &str, placeholder: Option<&str>) -> PreferenceItem {
    PreferenceItem {
        pref_type: PreferenceType::TextInputGroup as i32,
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        placeholder: placeholder.map(ToOwned::to_owned),
        ..Default::default()
    }
}

/// Constructs a boolean toggle preference definition with matching default and initial values.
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

/// Constructs a dropdown preference definition from `(id, label)` pairs.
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

/// Reads and deserializes a non-secure preference value by `key`.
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

/// Reads a string preference value and trims surrounding whitespace.
fn get_trimmed_string_pref(key: &str) -> Option<String> {
    get_typed_pref::<String>(key).map(|value| value.trim().to_owned())
}

/// Reads a credential from secure storage, falling back to regular preferences when absent.
fn get_secure_or_pref(key: &str) -> Option<String> {
    if let Ok(resp) = get_secure(GetSecureRequest {
        data: Some(PreferenceData {
            key: key.into(),
            value: None,
        }),
    }) && let Some(val) = resp
        .data
        .and_then(|data| cast_prefdata::<String>(data).ok().flatten())
        .map(|s| s.trim().to_owned())
        && !val.is_empty()
    {
        return Some(val);
    }
    get_trimmed_string_pref(key).filter(|val| !val.is_empty())
}

/// Deserializes a protobuf `PreferenceData` payload into `T`.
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
