//! Jellyfin/Emby preference registration, settings loading, and session storage.

use moosync_edk::{
    MoosyncResult,
    api::{
        delete_secure, dropdown_pref, get_preference, get_secure, register_user_preference,
        set_secure, text_input_pref, toggle_pref,
    },
    error,
    types::{
        PreferenceItem, PreferenceOption, PreferenceType, PreferenceValue,
        RegisterUserPreferenceRequest, StatusDot, StatusDotColor, StatusDotList, preference_value,
    },
};

use crate::jellyfin_client::SavedSession;
use crate::mapper::AudioQuality;

pub const PREF_STATUS: &str = "jellyfin_status";
pub const PREF_SERVER_URL: &str = "jellyfin_server_url";
pub const PREF_USERNAME: &str = "jellyfin_username";
pub const PREF_PASSWORD: &str = "jellyfin_password";
pub const PREF_API_KEY: &str = "jellyfin_api_key";
pub const PREF_MUSIC_LIBRARY: &str = "jellyfin_music_library";
pub const PREF_AUDIO_QUALITY: &str = "jellyfin_audio_quality";
pub const PREF_VIRTUAL_PLAYLISTS: &str = "jellyfin_virtual_playlists";
pub const PREF_PLAYBACK_REPORTING: &str = "jellyfin_playback_reporting";
pub const PREF_CROSS_PROVIDER_METADATA: &str = "jellyfin_cross_provider_metadata";
pub const PREF_FALLBACK_PLAYBACK: &str = "jellyfin_fallback_playback";
pub const RELEVANT_PREFS: &[&str] = &[
    PREF_SERVER_URL,
    PREF_USERNAME,
    PREF_PASSWORD,
    PREF_API_KEY,
    PREF_MUSIC_LIBRARY,
    PREF_AUDIO_QUALITY,
    PREF_VIRTUAL_PLAYLISTS,
    PREF_PLAYBACK_REPORTING,
    PREF_CROSS_PROVIDER_METADATA,
    PREF_FALLBACK_PLAYBACK,
];
const SECURE_SESSION_KEY: &str = "jellyfin_session";

#[derive(Debug, Clone)]
pub struct Settings {
    pub server_url: String,
    pub username: String,
    pub password: String,
    pub api_key: String,
    pub music_library_id: String,
    pub audio_quality: AudioQuality,
    pub virtual_playlists: bool,
    pub playback_reporting: bool,
    pub cross_provider_metadata: bool,
    pub fallback_playback: bool,
}

impl Settings {
    pub fn active_library_id(&self) -> Option<&str> {
        let id = self.music_library_id.trim();
        (!id.is_empty() && id != "all").then_some(id)
    }
}

pub fn status_item(title: &str, subtitle: &str, color: StatusDotColor) -> PreferenceItem {
    PreferenceItem {
        id: PREF_STATUS.to_string(),
        pref_type: PreferenceType::StatusGroup as i32,
        title: "Connection Status".to_string(),
        subtitle: "Jellyfin / Emby server connection status".to_string(),
        value: Some(PreferenceValue {
            value: Some(preference_value::Value::StatusList(StatusDotList {
                values: vec![StatusDot {
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    color: color as i32,
                }],
            })),
        }),
        ..Default::default()
    }
}

pub fn music_library_item(libraries: &[(String, String)]) -> PreferenceItem {
    let mut options = vec![PreferenceOption {
        id: "all".to_string(),
        label: "All Music Libraries".to_string(),
    }];
    options.extend(libraries.iter().map(|(id, name)| PreferenceOption {
        id: id.clone(),
        label: name.clone(),
    }));
    PreferenceItem {
        id: PREF_MUSIC_LIBRARY.to_string(),
        pref_type: PreferenceType::DropdownGroup as i32,
        title: "Music Library".to_string(),
        subtitle: "Limit browsing and search to a specific music library".to_string(),
        options,
        default: Some(PreferenceValue {
            value: Some(preference_value::Value::StringValue("all".to_string())),
        }),
        ..Default::default()
    }
}

pub fn register_prefs(status: PreferenceItem, libs: &[(String, String)]) -> MoosyncResult<()> {
    let mut server_url_pref = text_input_pref(
        PREF_SERVER_URL,
        "Server URL",
        "URL to your Jellyfin or Emby server (e.g. https://music.example.com)",
        None,
    );
    server_url_pref.placeholder = Some("http://localhost:8096".to_string());

    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            status,
            server_url_pref,
            text_input_pref(
                PREF_USERNAME,
                "Username",
                "Account username (or target user when using an API key)",
                None,
            ),
            text_input_pref(
                PREF_PASSWORD,
                "Password",
                "Password (leave blank to use Quick Connect or API key)",
                None,
            ),
            text_input_pref(
                PREF_API_KEY,
                "API Key",
                "Optional API key (alternative to password or Quick Connect)",
                None,
            ),
            music_library_item(libs),
            dropdown_pref(
                PREF_AUDIO_QUALITY,
                "Audio Quality",
                "Direct play original audio or transcode to MP3",
                "original",
                &[
                    ("original", "Original (Direct Play)"),
                    ("320", "320 kbps MP3"),
                    ("192", "192 kbps MP3"),
                    ("128", "128 kbps MP3"),
                ],
            ),
            toggle_pref(
                PREF_VIRTUAL_PLAYLISTS,
                "Virtual Playlists",
                "Include All Songs, Favorites, Recently Added, and Most Played",
                true,
            ),
            toggle_pref(
                PREF_PLAYBACK_REPORTING,
                "Playback Reporting & Scrobble",
                "Report now-playing state, progress, and played items to the server",
                true,
            ),
            toggle_pref(
                PREF_CROSS_PROVIDER_METADATA,
                "Cross-Provider Cover Art & Lyrics",
                "Search your server for cover art and lyrics on non-Jellyfin tracks",
                true,
            ),
            toggle_pref(
                PREF_FALLBACK_PLAYBACK,
                "Fallback Playback Resolution",
                "Match non-Jellyfin tracks by title and artist for playback",
                false,
            ),
        ],
    })?;
    Ok(())
}

fn secure_str(key: &str) -> Option<String> {
    get_secure::<String>(key).ok().flatten().filter(|s| !s.is_empty())
}

fn pref_str(key: &str) -> String {
    get_preference::<String>(key).ok().flatten().unwrap_or_default()
}

fn pref_bool(key: &str, default: bool) -> bool {
    if let Ok(Some(b)) = get_preference::<bool>(key) {
        return b;
    }
    match get_preference::<String>(key)
        .ok()
        .flatten()
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("true" | "1" | "yes") => true,
        Some("false" | "0" | "no") => false,
        _ => default,
    }
}

pub fn load_settings() -> Settings {
    let server_url = pref_str(PREF_SERVER_URL);
    let username = pref_str(PREF_USERNAME);
    let password = secure_str(PREF_PASSWORD).unwrap_or_else(|| pref_str(PREF_PASSWORD));
    let api_key = secure_str(PREF_API_KEY).unwrap_or_else(|| pref_str(PREF_API_KEY));
    let lib = pref_str(PREF_MUSIC_LIBRARY);
    Settings {
        server_url,
        username,
        password,
        api_key,
        music_library_id: if lib.is_empty() { "all".to_string() } else { lib },
        audio_quality: AudioQuality::from_pref(&pref_str(PREF_AUDIO_QUALITY)),
        virtual_playlists: pref_bool(PREF_VIRTUAL_PLAYLISTS, true),
        playback_reporting: pref_bool(PREF_PLAYBACK_REPORTING, true),
        cross_provider_metadata: pref_bool(PREF_CROSS_PROVIDER_METADATA, true),
        fallback_playback: pref_bool(PREF_FALLBACK_PLAYBACK, false),
    }
}

pub fn load_session() -> Option<SavedSession> {
    match get_secure::<SavedSession>(SECURE_SESSION_KEY) {
        Ok(s) => s,
        Err(err) => {
            error!("Failed to parse saved session: {err}");
            None
        }
    }
}

pub fn save_session(session: Option<&SavedSession>) {
    let res = match session {
        Some(s) => set_secure(SECURE_SESSION_KEY, s),
        None => delete_secure(SECURE_SESSION_KEY),
    };
    if let Err(err) = res {
        error!("Failed to save session: {err}");
    }
}
