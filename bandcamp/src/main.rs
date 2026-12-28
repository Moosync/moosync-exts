#![no_main]

use std::collections::HashSet;
use std::sync::Mutex;

use moosync_edk::{
    api::{DatabaseEvents, Extension, PlayerEvents, PlayerProvider, register_oauth},
    error,
    handler::register_extension,
    info,
    types::RegisterOauthRequest,
    warn,
};
use reqwest::Client;

mod accounts;
mod cache_keys;
mod config;
mod context_menu;
mod discover;
mod fan_api;
mod lyrics;
mod lyrics_parser;
mod mapper;
mod matching;
mod pagination;
mod provider;
mod recommendations;
mod url_parser;

use config::{BANDCAMP_OAUTH_ROUTE, load_identity_cookie, register_prefs};
use fan_api::{FanIdentity, verify_identity};

pub(crate) struct BandcampExtension {
    pub(crate) client: Client,
    pub(crate) cookie: Mutex<Option<String>>,
    pub(crate) identity: Mutex<Option<FanIdentity>>,
    pub(crate) wishlist_ids: Mutex<HashSet<u64>>,
    pub(crate) attempted_covers: Mutex<HashSet<String>>,
}

impl BandcampExtension {
    pub(crate) fn new() -> Self {
        let client = Client::new();
        let saved_cookie = load_identity_cookie();
        let verified_fan = saved_cookie.as_deref().and_then(|cookie| {
            match verify_identity(&client, cookie) {
                Ok(fan) => Some(fan),
                Err(err) => {
                    warn!("Stored Bandcamp identity cookie failed verification: {err}");
                    None
                }
            }
        });
        Self {
            client,
            cookie: Mutex::new(if verified_fan.is_some() {
                saved_cookie
            } else {
                None
            }),
            identity: Mutex::new(verified_fan),
            wishlist_ids: Mutex::new(HashSet::new()),
            attempted_covers: Mutex::new(HashSet::new()),
        }
    }
}

impl Extension for BandcampExtension {}
impl DatabaseEvents for BandcampExtension {}
impl PlayerEvents for BandcampExtension {}
impl PlayerProvider for BandcampExtension {}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing Bandcamp extension");
    let extension = BandcampExtension::new();
    extension.sync_account();
    if let Err(err) = register_extension(Box::new(extension)) {
        error!("Failed to register Bandcamp extension: {err:?}");
        return;
    }
    if let Err(err) = register_oauth(RegisterOauthRequest {
        url: BANDCAMP_OAUTH_ROUTE.into(),
    }) {
        error!("Failed to register Bandcamp oauth route: {err:?}");
    }
    if let Err(err) = register_prefs() {
        error!("Failed to register Bandcamp preferences: {err:?}");
    }
    info!("Initialized Bandcamp extension");
}

fn main() {}
