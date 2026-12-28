//! Bandcamp preference registration and secure cookie storage helpers.

use moosync_edk::{
    MoosyncResult,
    api::{
        delete_secure, get_bool_pref, get_secure, register_user_preference, set_secure,
        text_input_pref, toggle_pref,
    },
    error,
    types::RegisterUserPreferenceRequest,
};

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

pub fn register_prefs() -> MoosyncResult<()> {
    register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            text_input_pref(
                PREF_IDENTITY_COOKIE,
                "Identity Cookie",
                "Optional Bandcamp identity cookie for manual login fallback",
                None,
            ),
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
    get_secure::<String>(PREF_IDENTITY_COOKIE)
        .ok()
        .flatten()
        .and_then(|s| extract_identity_cookie(&s))
}

pub fn save_identity_cookie(cookie: Option<&str>) -> MoosyncResult<()> {
    match cookie {
        Some(token) => set_secure(PREF_IDENTITY_COOKIE, &token),
        None => delete_secure(PREF_IDENTITY_COOKIE),
    }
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
