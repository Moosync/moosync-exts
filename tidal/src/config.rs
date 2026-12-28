//! TIDAL v1 Device Code configuration, secure session storage, and user preferences.

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{delete_secure, get_preference, get_secure, register_user_preference, set_secure},
    cache::{get_cache, set_cache_with_ttl},
    error,
    types::{
        PreferenceItem, PreferenceOption, PreferenceType, PreferenceValue,
        RegisterUserPreferenceRequest, preference_value,
    },
    warn,
};
use serde::{Deserialize, Serialize};
use tidalrs::{AudioQuality, Authz};

use crate::cache_keys::{self, CREDENTIALS_CACHE_TTL_SECS};
use crate::credentials::{
    OAuthClientCredentials, PYTHON_TIDAL_SESSION_URL, bundled_credentials,
    parse_python_tidal_session,
};

pub const ACCOUNT_ID: &str = "tidal";
pub const ACCOUNT_NAME: &str = "TIDAL";
pub const ACCOUNT_COLOR: &str = "#000000";
pub const TIDAL_OAUTH_ROUTE: &str = "tidal";

const SECURE_SESSION_KEY: &str = "tidal_session";
const SECURE_DEVICE_CODE_KEY: &str = "tidal_pending_device_code";

pub const PREF_AUDIO_QUALITY: &str = "tidal_audio_quality";
pub const PREF_CROSS_PROVIDER_METADATA: &str = "tidal_cross_provider_metadata";
pub const PREF_FALLBACK_PLAYBACK: &str = "tidal_fallback_playback";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSession {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub user_id: Option<u64>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub expires_timestamp: Option<u64>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
}

impl StoredSession {
    pub fn from_authz(
        authz: &Authz,
        username: Option<String>,
        client_id: Option<String>,
        client_secret: Option<String>,
    ) -> Self {
        Self {
            access_token: authz.access_token.clone(),
            refresh_token: authz.refresh_token.clone(),
            user_id: authz.user_id,
            country_code: authz.country_code.clone(),
            expires_timestamp: authz.expires_timestamp,
            username,
            client_id,
            client_secret,
        }
    }

    pub fn to_authz(&self) -> Authz {
        Authz::new(
            self.access_token.clone(),
            self.refresh_token.clone(),
            self.user_id,
            self.country_code.clone(),
            self.expires_timestamp,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedCredentials {
    client_id: String,
    client_secret: String,
}

pub fn load_or_fetch_credentials(
    http_client: &reqwest::Client,
    force_refresh: bool,
) -> OAuthClientCredentials {
    let cache_key = cache_keys::oauth_client_credentials();
    if !force_refresh
        && let Ok(Some(cached)) = get_cache::<CachedCredentials>(&cache_key)
    {
        let creds = OAuthClientCredentials {
            client_id: cached.client_id,
            client_secret: cached.client_secret,
        };
        if creds.is_valid() {
            return creds;
        }
    }

    match block_on(http_client.get(PYTHON_TIDAL_SESSION_URL).send()) {
        Ok(resp) => match block_on(resp.text()) {
            Ok(body) => {
                if let Some(parsed) = parse_python_tidal_session(&body) {
                    let cached = CachedCredentials {
                        client_id: parsed.client_id.clone(),
                        client_secret: parsed.client_secret.clone(),
                    };
                    let _ = set_cache_with_ttl(
                        &cache_key,
                        &cached,
                        Some(CREDENTIALS_CACHE_TTL_SECS),
                    );
                    return parsed;
                }
                warn!("Failed to parse TIDAL client credentials from upstream session.py; using bundled fallback");
            }
            Err(err) => {
                warn!("Failed to read TIDAL client credentials response body: {err}; using bundled fallback");
            }
        },
        Err(err) => {
            warn!("Failed to fetch TIDAL client credentials: {err}; using bundled fallback");
        }
    }

    bundled_credentials()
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
    let raw = get_preference::<String>(PREF_AUDIO_QUALITY)
        .ok()
        .flatten()
        .unwrap_or_else(|| "LOSSLESS".into());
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
    get_preference::<bool>(PREF_CROSS_PROVIDER_METADATA)
        .ok()
        .flatten()
        .unwrap_or(true)
}

pub fn fallback_playback_enabled() -> bool {
    get_preference::<bool>(PREF_FALLBACK_PLAYBACK)
        .ok()
        .flatten()
        .unwrap_or(false)
}

pub fn load_session() -> Option<StoredSession> {
    get_secure::<StoredSession>(SECURE_SESSION_KEY)
        .ok()
        .flatten()
}

pub fn save_session(session: Option<&StoredSession>) {
    let res = match session {
        Some(s) => set_secure(SECURE_SESSION_KEY, s),
        None => delete_secure(SECURE_SESSION_KEY),
    };
    if let Err(err) = res {
        error!("Failed to persist TIDAL session: {err}");
    }
}

pub fn load_pending_device_code() -> Option<String> {
    get_secure::<String>(SECURE_DEVICE_CODE_KEY)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
}

pub fn save_pending_device_code(device_code: Option<&str>) {
    let res = match device_code {
        Some(code) => set_secure(SECURE_DEVICE_CODE_KEY, &code),
        None => delete_secure(SECURE_DEVICE_CODE_KEY),
    };
    if let Err(err) = res {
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
