use std::collections::{HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

use moosync_edk::{
    MoosyncResult,
    api::{get_cache, register_oauth, register_user_preference, set_account},
    handler::register_extension,
    impl_default_traits, info,
    types::{
        ExtensionAccountDetail, PreferenceItem, RegisterOauthRequest,
        RegisterUserPreferenceRequest, SetAccountRequest, Song, StatusDotColor,
    },
    warn,
};

mod accounts;
mod config;
mod context_menu;
mod emby;
mod jellyfin_client;
mod mapper;
mod player_events;
mod provider;
mod recommendations;
mod url_parser;

use config::{
    Settings, load_session, load_settings, music_library_item, register_prefs, save_session,
    status_item,
};
use jellyfin_client::JellyfinClient;
use mapper::{PACKAGE_NAME, is_jellyfin_id};

#[derive(Debug, Clone)]
pub(crate) struct ActivePlayback {
    pub(crate) item_id: String,
    pub(crate) play_session_id: String,
    pub(crate) is_paused: bool,
    pub(crate) last_position_ticks: u64,
}

pub(crate) struct JellyfinState {
    pub(crate) settings: Settings,
    pub(crate) playback: Option<ActivePlayback>,
    pub(crate) session_seq: u64,
    pub(crate) attempted_covers: HashSet<String>,
}

pub(crate) struct JellyfinExtension {
    pub(crate) client: Mutex<JellyfinClient>,
    pub(crate) state: Mutex<JellyfinState>,
}

impl JellyfinExtension {
    fn new() -> Self {
        let settings = load_settings();
        let session = load_session();
        Self {
            client: Mutex::new(JellyfinClient::new(session)),
            state: Mutex::new(JellyfinState {
                settings,
                playback: None,
                session_seq: 0,
                attempted_covers: HashSet::new(),
            }),
        }
    }

    pub(crate) fn cache_scope(&self) -> MoosyncResult<String> {
        let client = self.client.lock().unwrap();
        let s = client.require_session()?;
        Ok(cache_scope(&s.server_url, &s.user_id))
    }

    pub(crate) fn is_own_song(&self, song: &Song) -> bool {
        let Some(inner) = song.song.as_ref() else {
            return false;
        };
        inner.id.as_deref().is_some_and(is_jellyfin_id)
            || inner
                .playback_url
                .as_ref()
                .is_some_and(|p| is_jellyfin_id(&p.url))
            || inner
                .extension
                .as_deref()
                .is_some_and(|e| e.contains("jellyfin"))
    }

    pub(crate) fn sync_account(&self) {
        let (logged_in, username) = match &self.client.lock().unwrap().session {
            Some(s) => (true, Some(s.username.clone())),
            None => (false, None),
        };
        let _ = set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "jellyfin".to_string(),
                package_name: PACKAGE_NAME.to_string(),
                name: "Jellyfin / Emby".to_string(),
                bg_color: "#AA5CC3".to_string(),
                icon: String::new(),
                logged_in,
                username,
            }),
        });
    }

    pub(crate) fn status_and_libs(&self) -> (PreferenceItem, Vec<(String, String)>) {
        let server_url = self.state.lock().unwrap().settings.server_url.clone();
        let client = self.client.lock().unwrap();
        let item = match &client.session {
            Some(s) => {
                let flavor = if s.is_emby { "Emby" } else { "Jellyfin" };
                let server = s.server_name.as_deref().unwrap_or(&s.server_url);
                let sub = match s.server_version.as_deref().filter(|v| !v.is_empty()) {
                    Some(v) => format!("Signed in as {} · v{v}", s.username),
                    None => format!("Signed in as {}", s.username),
                };
                status_item(
                    &format!("Connected to {server} ({flavor})"),
                    &sub,
                    StatusDotColor::Info,
                )
            }
            None => {
                let sub = if server_url.trim().is_empty() {
                    "Set Server URL to get started"
                } else {
                    "Not logged in"
                };
                status_item("Disconnected", sub, StatusDotColor::Off)
            }
        };
        (item, client.libraries.clone())
    }

    pub(crate) fn update_status_and_libraries(&self) {
        let (status, libs) = self.status_and_libs();
        let _ = register_user_preference(RegisterUserPreferenceRequest {
            prefs: vec![status, music_library_item(&libs)],
        });
    }

    pub(crate) fn finish_login(&self) {
        let session = {
            let mut client = self.client.lock().unwrap();
            if let Err(err) = client.fetch_music_libraries() {
                warn!("Failed to fetch music libraries: {err}");
            }
            client.session.clone()
        };
        save_session(session.as_ref());
        self.sync_account();
        self.update_status_and_libraries();
    }
}

impl_default_traits!(JellyfinExtension: DatabaseEvents, PlayerProvider);

fn cache_scope(server_url: &str, user_id: &str) -> String {
    let mut hasher = DefaultHasher::new();
    server_url.trim_end_matches('/').hash(&mut hasher);
    user_id.hash(&mut hasher);
    format!("jf:{:016x}", hasher.finish())
}

pub(crate) fn playlist_epoch(scope: &str, playlist_id: &str) -> u64 {
    get_cache::<u64>(&format!("{scope}:pl_epoch:{playlist_id}"))
        .ok()
        .flatten()
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing Jellyfin/Emby Rust extension");
    let extension = JellyfinExtension::new();
    {
        let mut client = extension.client.lock().unwrap();
        if client.session.is_some() {
            let _ = client.fetch_music_libraries();
        }
    }
    let (status, libs) = extension.status_and_libs();
    extension.sync_account();
    register_extension(Box::new(extension)).unwrap();
    let _ = register_prefs(status, &libs);
    let _ = register_oauth(RegisterOauthRequest {
        url: "jellyfinquickconnect".to_string(),
    });
    info!("Initialized Jellyfin/Emby Rust extension");
}

fn main() {}
