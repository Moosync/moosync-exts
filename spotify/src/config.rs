use moosync_edk::{
    MoosyncResult,
    api::{delete_secure, get_preference, get_secure, register_user_preference, set_secure},
    error,
    types::{
        PreferenceItem, PreferenceOption, PreferenceType, PreferenceValue,
        RegisterUserPreferenceRequest, preference_value,
    },
};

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
    if let Some(val) = get_secure::<String>(key)?
        && !val.is_empty()
    {
        return Ok(Some(val));
    }
    get_preference::<String>(key)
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
    get_secure::<TokenHolder>(PREF_TOKENS)
}

pub fn save_tokens(tokens: Option<TokenHolder>) {
    let res = match tokens {
        Some(ref t) => set_secure(PREF_TOKENS, t),
        None => delete_secure(PREF_TOKENS),
    };
    if let Err(err) = res {
        error!("Failed to set tokens in secure storage: {}", err);
    }
}

pub fn clear_tokens() {
    if let Err(err) = delete_secure(PREF_TOKENS) {
        error!("Failed to clear tokens from secure storage: {}", err);
    }
}

pub fn load_soloist_api_key() -> String {
    if let Ok(Some(key)) = get_secure::<String>(PREF_SOLOIST_API_KEY)
        && !key.is_empty()
    {
        return key;
    }

    get_preference::<String>(PREF_SOLOIST_API_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub fn load_soloist_port() -> u16 {
    get_preference::<String>(PREF_SOLOIST_WS_PORT)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(DEFAULT_SOLOIST_PORT)
}

pub fn load_soloist_audio_quality() -> SoloistAudioQuality {
    get_preference::<String>(PREF_SOLOIST_AUDIO_QUALITY)
        .ok()
        .flatten()
        .map(|value| SoloistAudioQuality::from_str_or_default(&value))
        .unwrap_or_default()
}
