#![no_main]

use std::collections::HashSet;
use std::sync::Mutex;

use moosync_edk::{
    api::{
        DatabaseEvents, Extension, PlayerEvents, PlayerProvider, get_network_status, register_oauth,
    },
    error,
    handler::register_extension,
    info,
    types::{GetNetworkStatusRequest, RegisterOauthRequest},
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
    pub(crate) offline_with_cookie: bool,
}

impl BandcampExtension {
    pub(crate) fn is_online() -> bool {
        match get_network_status(GetNetworkStatusRequest {}) {
            Ok(resp) => resp.is_online,
            Err(err) => {
                error!("Failed to query network status: {err:?}");
                true
            }
        }
    }

    pub(crate) fn new() -> Self {
        let client = Client::new();
        let saved_cookie = load_identity_cookie();
        let online = Self::is_online();
        let offline_with_cookie = saved_cookie.is_some() && !online;
        let verified_fan = if online {
            saved_cookie
                .as_deref()
                .and_then(|cookie| match verify_identity(&client, cookie) {
                    Ok(fan) => Some(fan),
                    Err(err) => {
                        warn!("Stored Bandcamp identity cookie failed verification: {err}");
                        None
                    }
                })
        } else {
            None
        };
        let keep_cookie = verified_fan.is_some() || offline_with_cookie;
        Self {
            client,
            cookie: Mutex::new(if keep_cookie { saved_cookie } else { None }),
            identity: Mutex::new(verified_fan),
            wishlist_ids: Mutex::new(HashSet::new()),
            attempted_covers: Mutex::new(HashSet::new()),
            offline_with_cookie,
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
    if !extension.offline_with_cookie {
        extension.sync_account();
    }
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
