//! Subsonic / OpenSubsonic Moosync WASM extension entrypoint.

use std::collections::HashSet;
use std::sync::Mutex;

use moosync_edk::{
    api::{DatabaseEvents, Extension, PlayerProvider, get_network_status},
    error,
    handler::register_extension,
    info,
    types::GetNetworkStatusRequest,
};

mod accounts;
mod cache_keys;
mod client;
mod config;
mod context_menu;
mod mapper;
mod matching;
mod player_events;
mod provider;
mod recommendations;
mod url_parser;

use client::SubsonicSession;
use config::{register_prefs, status_preference_item};

pub(crate) struct SubsonicExtension {
    pub(crate) session: Mutex<SubsonicSession>,
    pub(crate) attempted_cover_keys: Mutex<HashSet<String>>,
    pub(crate) attempted_lyrics_keys: Mutex<HashSet<String>>,
}

impl SubsonicExtension {
    /// Creates a new extension instance with empty session and miss-tracking sets.
    pub(crate) fn new() -> Self {
        Self {
            session: Mutex::new(SubsonicSession::new()),
            attempted_cover_keys: Mutex::new(HashSet::new()),
            attempted_lyrics_keys: Mutex::new(HashSet::new()),
        }
    }
}

impl DatabaseEvents for SubsonicExtension {}
impl PlayerProvider for SubsonicExtension {}
impl Extension for SubsonicExtension {}

pub(crate) fn is_online() -> bool {
    match get_network_status(GetNetworkStatusRequest {}) {
        Ok(resp) => resp.is_online,
        Err(err) => {
            error!("Failed to query network status: {:?}", err);
            true
        }
    }
}

/// Initializes the extension, connects if configured, and registers handlers and preferences.
#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing SubsonicExtension");
    let extension = SubsonicExtension::new();
    let should_sync_account = if is_online() {
        let _ = extension.session.lock().unwrap().connect();
        true
    } else {
        let mut session = extension.session.lock().unwrap();
        let _ = session.load_offline();
        !session.has_config()
    };
    if should_sync_account {
        extension.sync_account();
    }
    let status_item = {
        let session = extension.session.lock().unwrap();
        status_preference_item(&session.status)
    };
    register_extension(Box::new(extension)).unwrap();
    let _ = register_prefs(status_item);
    info!("Initialized SubsonicExtension");
}

/// Empty binary stub required by the `cdylib` crate layout.
fn main() {}
