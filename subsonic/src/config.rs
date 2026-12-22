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

pub const MISSING_CONFIG_INSTRUCTIONS: &str = "Open Settings -> Extensions -> Subsonic and configure your Server URL along with either an OpenSubsonic API Key or Username + Password.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthMode {
    ApiKey(String),
    Token { username: String, password: String },
    Plain { username: String, password: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubsonicConfig {
    pub server_url: String,
    pub auth: AuthMode,
    pub transcode_format: Option<String>,
    pub max_bitrate: Option<u32>,
    pub scrobble_enabled: bool,
    pub show_virtual_playlists: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    Unconfigured(String),
    Connected(String),
    Error(String),
}

pub fn is_pref_key(key: &str, name: &str) -> bool {
    key == name
        || key
            .strip_suffix(name)
            .is_some_and(|prefix| prefix.ends_with(':'))
}

pub fn is_auth_pref_key(key: &str) -> bool {
    is_pref_key(key, PREF_SERVER_URL)
        || is_pref_key(key, PREF_API_KEY)
        || is_pref_key(key, PREF_USERNAME)
        || is_pref_key(key, PREF_PASSWORD)
        || is_pref_key(key, PREF_LEGACY_AUTH)
}

pub fn is_behavior_pref_key(key: &str) -> bool {
    is_pref_key(key, PREF_TRANSCODE_FORMAT)
        || is_pref_key(key, PREF_MAX_BITRATE)
        || is_pref_key(key, PREF_SCROBBLE_ENABLED)
        || is_pref_key(key, PREF_SHOW_VIRTUAL_PLAYLISTS)
}

pub fn status_preference_item(status: &ConnectionStatus) -> PreferenceItem {
    let (subtitle, color) = match status {
        ConnectionStatus::Unconfigured(msg) => (msg.clone(), StatusDotColor::Off),
        ConnectionStatus::Connected(msg) => (msg.clone(), StatusDotColor::Info),
        ConnectionStatus::Error(msg) => (msg.clone(), StatusDotColor::Error),
    };

    PreferenceItem {
        id: PREF_STATUS.into(),
        pref_type: PreferenceType::StatusGroup as i32,
        title: "Subsonic Server Status".into(),
        subtitle: subtitle.clone(),
        value: Some(PreferenceValue {
            value: Some(preference_value::Value::StatusList(StatusDotList {
                values: vec![StatusDot {
                    title: match status {
                        ConnectionStatus::Unconfigured(_) => "Not configured".into(),
                        ConnectionStatus::Connected(_) => "Connected".into(),
                        ConnectionStatus::Error(_) => "Connection error".into(),
                    },
                    subtitle,
                    color: color as i32,
                }],
            })),
        }),
        ..Default::default()
    }
}

pub fn register_prefs(status_item: PreferenceItem) -> MoosyncResult<()> {
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            status_item,
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                id: PREF_SERVER_URL.into(),
                title: "Server URL".into(),
                subtitle: "Base URL of your Subsonic or OpenSubsonic server".into(),
                placeholder: Some("https://music.example.com".into()),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                id: PREF_API_KEY.into(),
                title: "OpenSubsonic API Key".into(),
                subtitle: "Optional OpenSubsonic API key (overrides username/password if set)"
                    .into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                id: PREF_USERNAME.into(),
                title: "Username".into(),
                subtitle: "Username for your Subsonic account".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                id: PREF_PASSWORD.into(),
                title: "Password".into(),
                subtitle: "Password for your Subsonic account".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::ToggleGroup as i32,
                id: PREF_LEGACY_AUTH.into(),
                title: "Legacy Authentication".into(),
                subtitle: "Use hex-encoded password auth (p=enc:...) for older servers or LDAP"
                    .into(),
                default: Some(bool_pref_value(false)),
                value: Some(bool_pref_value(false)),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::DropdownGroup as i32,
                id: PREF_TRANSCODE_FORMAT.into(),
                title: "Transcode Format".into(),
                subtitle: "Requested audio format for streaming playback".into(),
                default: Some(string_pref_value("raw")),
                value: Some(string_pref_value("raw")),
                options: vec![
                    pref_option("raw", "Original (No transcoding)"),
                    pref_option("opus", "Opus"),
                    pref_option("mp3", "MP3"),
                    pref_option("aac", "AAC"),
                    pref_option("flac", "FLAC"),
                ],
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::DropdownGroup as i32,
                id: PREF_MAX_BITRATE.into(),
                title: "Max Bitrate".into(),
                subtitle: "Maximum streaming bitrate in kbps (0 = unlimited / original)".into(),
                default: Some(string_pref_value("0")),
                value: Some(string_pref_value("0")),
                options: vec![
                    pref_option("0", "Unlimited (Original)"),
                    pref_option("128", "128 kbps"),
                    pref_option("192", "192 kbps"),
                    pref_option("256", "256 kbps"),
                    pref_option("320", "320 kbps"),
                ],
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::ToggleGroup as i32,
                id: PREF_SCROBBLE_ENABLED.into(),
                title: "Scrobble & Now Playing".into(),
                subtitle: "Report currently playing tracks and scrobbles to your Subsonic server"
                    .into(),
                default: Some(bool_pref_value(true)),
                value: Some(bool_pref_value(true)),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::ToggleGroup as i32,
                id: PREF_SHOW_VIRTUAL_PLAYLISTS.into(),
                title: "Show Virtual Smart Playlists".into(),
                subtitle: "Include All Songs, Starred, Recently Added, Most Played, Recently Played, Highest Rated, and Random Mix".into(),
                default: Some(bool_pref_value(true)),
                value: Some(bool_pref_value(true)),
                ..Default::default()
            },
        ],
    })?;
    Ok(())
}

pub fn load_config() -> MoosyncResult<Option<SubsonicConfig>> {
    let raw_url = get_string_pref(PREF_SERVER_URL).unwrap_or_default();
    let server_url = normalize_server_url(&raw_url);
    if server_url.is_empty() {
        return Ok(None);
    }

    let api_key = get_secure_or_pref(PREF_API_KEY).unwrap_or_default();
    let auth = if !api_key.is_empty() {
        AuthMode::ApiKey(api_key)
    } else {
        let username = get_string_pref(PREF_USERNAME).unwrap_or_default();
        let password = get_secure_or_pref(PREF_PASSWORD).unwrap_or_default();
        if username.is_empty() || password.is_empty() {
            return Ok(None);
        }
        if get_bool_pref(PREF_LEGACY_AUTH).unwrap_or(false) {
            AuthMode::Plain { username, password }
        } else {
            AuthMode::Token { username, password }
        }
    };

    let transcode_raw = get_string_pref(PREF_TRANSCODE_FORMAT).unwrap_or_else(|| "raw".into());
    let transcode_format = match transcode_raw.trim().to_lowercase().as_str() {
        "" | "raw" => None,
        other => Some(other.to_owned()),
    };

    let max_bitrate = get_string_pref(PREF_MAX_BITRATE)
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|rate| *rate > 0);

    let scrobble_enabled = get_bool_pref(PREF_SCROBBLE_ENABLED).unwrap_or(true);
    let show_virtual_playlists = get_bool_pref(PREF_SHOW_VIRTUAL_PLAYLISTS).unwrap_or(true);

    Ok(Some(SubsonicConfig {
        server_url,
        auth,
        transcode_format,
        max_bitrate,
        scrobble_enabled,
        show_virtual_playlists,
    }))
}

pub fn load_behavior_settings() -> (Option<String>, Option<u32>, bool, bool) {
    let transcode_raw = get_string_pref(PREF_TRANSCODE_FORMAT).unwrap_or_else(|| "raw".into());
    let transcode_format = match transcode_raw.trim().to_lowercase().as_str() {
        "" | "raw" => None,
        other => Some(other.to_owned()),
    };
    let max_bitrate = get_string_pref(PREF_MAX_BITRATE)
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|rate| *rate > 0);
    let scrobble_enabled = get_bool_pref(PREF_SCROBBLE_ENABLED).unwrap_or(true);
    let show_virtual_playlists = get_bool_pref(PREF_SHOW_VIRTUAL_PLAYLISTS).unwrap_or(true);
    (
        transcode_format,
        max_bitrate,
        scrobble_enabled,
        show_virtual_playlists,
    )
}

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

fn pref_option(id: &str, label: &str) -> PreferenceOption {
    PreferenceOption {
        id: id.into(),
        label: label.into(),
    }
}

fn bool_pref_value(val: bool) -> PreferenceValue {
    PreferenceValue {
        value: Some(preference_value::Value::BoolValue(val)),
    }
}

fn string_pref_value(val: &str) -> PreferenceValue {
    PreferenceValue {
        value: Some(preference_value::Value::StringValue(val.into())),
    }
}

fn get_string_pref(key: &str) -> Option<String> {
    let resp = get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: key.into(),
            value: None,
        }),
    })
    .ok()?;
    resp.data
        .and_then(|data| cast_prefdata::<String>(data).ok().flatten())
        .map(|s| s.trim().to_owned())
}

fn get_bool_pref(key: &str) -> Option<bool> {
    let resp = get_preference(GetPreferenceRequest {
        data: Some(PreferenceData {
            key: key.into(),
            value: None,
        }),
    })
    .ok()?;
    resp.data
        .and_then(|data| cast_prefdata::<bool>(data).ok().flatten())
}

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
    get_string_pref(key).filter(|val| !val.is_empty())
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
