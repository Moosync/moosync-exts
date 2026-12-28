#![no_main]

use std::collections::HashSet;
use std::sync::Mutex;

use moosync_edk::{
    api::{is_online, register_oauth},
    error,
    handler::register_extension,
    impl_default_traits, info,
    types::RegisterOauthRequest,
    warn,
};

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
mod metadata;
mod pagination;
mod playback;
mod provider;
mod recommendations;
mod url_parser;

use config::{BANDCAMP_OAUTH_ROUTE, load_identity_cookie, register_prefs};
use fan_api::{FanIdentity, verify_identity};

#[derive(Default)]
pub(crate) struct BandcampState {
    pub(crate) cookie: Option<String>,
    pub(crate) identity: Option<FanIdentity>,
    pub(crate) wishlist_ids: HashSet<u64>,
    pub(crate) attempted_covers: HashSet<String>,
}

pub(crate) struct BandcampExtension {
    pub(crate) state: Mutex<BandcampState>,
    pub(crate) offline_with_cookie: bool,
}

impl BandcampExtension {
    pub(crate) fn new() -> Self {
        let saved_cookie = load_identity_cookie();
        let online = is_online();
        let offline_with_cookie = saved_cookie.is_some() && !online;
        let verified_fan = if online {
            saved_cookie
                .as_deref()
                .and_then(|cookie| match verify_identity(cookie) {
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
            state: Mutex::new(BandcampState {
                cookie: if keep_cookie { saved_cookie } else { None },
                identity: verified_fan,
                wishlist_ids: HashSet::new(),
                attempted_covers: HashSet::new(),
            }),
            offline_with_cookie,
        }
    }
}

impl_default_traits!(BandcampExtension: DatabaseEvents, PlayerEvents, PlayerProvider);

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
