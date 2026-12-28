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
mod credentials;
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
use credentials::{OAuthClientCredentials, bundled_credentials};

pub(crate) struct TidalExtension {
    pub(crate) client: Mutex<TidalClient>,
    pub(crate) http_client: Client,
    pub(crate) credentials: Mutex<OAuthClientCredentials>,
    pub(crate) session: Mutex<Option<StoredSession>>,
    pub(crate) pending_device_code: Mutex<Option<String>>,
    pub(crate) favorite_ids: Mutex<HashSet<u64>>,
    pub(crate) attempted_covers: Mutex<HashSet<String>>,
}

impl TidalExtension {
    pub(crate) fn new() -> Self {
        let saved = load_session();
        let initial_creds = saved
            .as_ref()
            .and_then(|s| match (s.client_id.as_deref(), s.client_secret.as_deref()) {
                (Some(id), Some(secret))
                    if !id.trim().is_empty() && !secret.trim().is_empty() =>
                {
                    Some(OAuthClientCredentials {
                        client_id: id.to_string(),
                        client_secret: secret.to_string(),
                    })
                }
                _ => None,
            })
            .unwrap_or_else(bundled_credentials);
        let client = match saved {
            Some(ref s) => build_client(&initial_creds).with_authz(s.to_authz()),
            None => build_client(&initial_creds),
        };
        Self {
            client: Mutex::new(client),
            http_client: Client::new(),
            credentials: Mutex::new(initial_creds),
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
