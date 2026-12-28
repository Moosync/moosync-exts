use moosync_edk::{
    MoosyncResult,
    api::{
        delete_secure, dropdown_pref, get_secure, get_secure_or_pref, get_trimmed_pref,
        register_user_preference, set_secure, text_input_pref,
    },
    error,
    types::{PreferenceItem, RegisterUserPreferenceRequest},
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
    let quality_options: Vec<(&str, &str)> = SoloistAudioQuality::ALL
        .iter()
        .map(|quality| (quality.as_str(), quality.label()))
        .collect();

    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            status_item,
            text_input_pref(PREF_CLIENT_ID, "Client ID", "Client ID for Spotify", None),
            text_input_pref(
                PREF_CLIENT_SECRET,
                "Client Secret",
                "Client Secret for Spotify",
                None,
            ),
            text_input_pref(
                PREF_SOLOIST_API_KEY,
                "Soloist API Key",
                "Spotify Soloist API Key for playback",
                None,
            ),
            text_input_pref(
                PREF_SOLOIST_WS_PORT,
                "Soloist WebSocket Port",
                &format!("WebSocket port for Spotify Soloist (default: {DEFAULT_SOLOIST_PORT})"),
                Some(&default_port),
            ),
            dropdown_pref(
                PREF_SOLOIST_AUDIO_QUALITY,
                "Soloist Audio Quality",
                "Audio streaming quality for Spotify Soloist (applied on next restart or track)",
                SoloistAudioQuality::Default.as_str(),
                &quality_options,
            ),
        ],
    })?;
    Ok(())
}

pub fn load_spotify_config() -> MoosyncResult<SpotifyConfig> {
    let client_secret = get_secure_or_pref(PREF_CLIENT_SECRET);
    let client_id = get_secure_or_pref(PREF_CLIENT_ID);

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
    get_secure_or_pref(PREF_SOLOIST_API_KEY).unwrap_or_default()
}

pub fn load_soloist_port() -> u16 {
    get_trimmed_pref(PREF_SOLOIST_WS_PORT)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(DEFAULT_SOLOIST_PORT)
}

pub fn load_soloist_audio_quality() -> SoloistAudioQuality {
    get_trimmed_pref(PREF_SOLOIST_AUDIO_QUALITY)
        .map(|value| SoloistAudioQuality::from_str_or_default(&value))
        .unwrap_or_default()
}
