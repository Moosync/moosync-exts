use std::collections::HashSet;
use std::sync::Mutex;

use moosync_edk::{
    api::{DatabaseEvents, Extension, PlayerProvider},
    handler::register_extension,
    info,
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

use client::SubsonicSession;
use config::{register_prefs, status_preference_item};

pub(crate) struct SubsonicExtension {
    pub(crate) session: Mutex<SubsonicSession>,
    pub(crate) attempted_cover_keys: Mutex<HashSet<String>>,
    pub(crate) attempted_lyrics_keys: Mutex<HashSet<String>>,
}

impl SubsonicExtension {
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

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing SubsonicExtension");
    let extension = SubsonicExtension::new();
    let _ = extension.session.lock().unwrap().connect();
    extension.sync_account();
    let status_item = {
        let session = extension.session.lock().unwrap();
        status_preference_item(&session.status)
    };
    register_extension(Box::new(extension)).unwrap();
    let _ = register_prefs(status_item);
    info!("Initialized SubsonicExtension");
}

fn main() {}
