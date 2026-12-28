#![no_main]

use std::collections::HashSet;
use std::sync::Mutex;

use moosync_edk::{
    api::{DatabaseEvents, Extension, PlayerEvents, PlayerProvider, PreferenceEvents, register_oauth},
    error,
    handler::register_extension,
    info,
    types::RegisterOauthRequest,
};
use reqwest::Client;
use tidalrs::TidalClient;

mod accounts;
mod cache_keys;
mod config;
mod context_menu;
mod extra_api;
mod lyrics;
mod mapper;
mod matching;
mod pagination;
mod provider;
mod recommendations;
mod url_parser;

use accounts::build_client;
use config::{StoredSession, TIDAL_OAUTH_ROUTE, load_pending_device_code, load_session, register_prefs};

pub(crate) struct TidalExtension {
    pub(crate) client: Mutex<TidalClient>,
    pub(crate) http_client: Client,
    pub(crate) session: Mutex<Option<StoredSession>>,
    pub(crate) pending_device_code: Mutex<Option<String>>,
    pub(crate) favorite_ids: Mutex<HashSet<u64>>,
    pub(crate) attempted_covers: Mutex<HashSet<String>>,
}

impl TidalExtension {
    pub(crate) fn new() -> Self {
        let saved = load_session();
        let client = match saved {
            Some(ref s) => build_client().with_authz(s.authz.clone()),
            None => build_client(),
        };
        Self {
            client: Mutex::new(client),
            http_client: Client::new(),
            session: Mutex::new(saved),
            pending_device_code: Mutex::new(load_pending_device_code()),
            favorite_ids: Mutex::new(HashSet::new()),
            attempted_covers: Mutex::new(HashSet::new()),
        }
    }
}

impl Extension for TidalExtension {}
impl DatabaseEvents for TidalExtension {}
impl PlayerEvents for TidalExtension {}
impl PlayerProvider for TidalExtension {}
impl PreferenceEvents for TidalExtension {}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing TIDAL extension");
    let extension = TidalExtension::new();
    extension.sync_account();
    if let Err(err) = register_extension(Box::new(extension)) {
        error!("Failed to register TIDAL extension: {err:?}");
        return;
    }
    if let Err(err) = register_oauth(RegisterOauthRequest {
        url: TIDAL_OAUTH_ROUTE.into(),
    }) {
        error!("Failed to register TIDAL oauth route: {err:?}");
    }
    if let Err(err) = register_prefs() {
        error!("Failed to register TIDAL preferences: {err:?}");
    }
    info!("Initialized TIDAL extension");
}

fn main() {}
