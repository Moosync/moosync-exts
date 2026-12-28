use std::sync::Mutex;

use client::{Builder, Client};
use moosync_edk::{
    api::{
        self, Accounts, ContextMenu, DatabaseEvents, Extension, PlayerEvents, PlayerProvider,
        PreferenceEvents, Provider,
    },
    error,
    handler::register_extension,
    info,
    types::{
        ExtensionAccountDetail, GetCurrentSongRequest, OauthCallbackRequest,
        OauthCallbackResponse, PerformAccountLoginRequest, PerformAccountLoginResponse,
        RegisterOauthRequest, ScrobbleRequest, SetAccountRequest, SongChangedRequest,
    },
    warn, MoosyncResult,
};

mod client;

struct LastFMExtension {
    client: Mutex<Client>,
}

impl LastFMExtension {
    fn sync_account(&self) {
        let client = self.client.lock().unwrap();
        let username = client.get_username();
        let _ = api::set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "lastfm".into(),
                package_name: "lastfm".into(),
                name: "Last.fm".into(),
                bg_color: "red".into(),
                icon: "".into(),
                logged_in: username.is_some(),
                username,
            }),
        });
    }

    fn fetch_session(&self) -> MoosyncResult<()> {
        match api::get_secure::<client::Session>("session") {
            Ok(Some(parsed_session)) => {
                {
                    let mut client = self.client.lock().unwrap();
                    client.set_session(parsed_session);
                }
                self.sync_account();
            }
            Ok(None) => warn!("Session could not be retrieved"),
            Err(err) => error!("Failed to parse existing session: {err}"),
        }

        Ok(())
    }
}

impl LastFMExtension {
    pub fn new() -> Self {
        Self {
            client: Mutex::new(
                Builder::new()
                    .with_api_key("85ac9a982f718673f1cdbb9d8d6fba19")
                    .with_secret("f075c733fe5c8bb55fbb338f2ac739b0")
                    .build(),
            ),
        }
    }
}

impl PlayerEvents for LastFMExtension {
    fn song_changed(&self, _: SongChangedRequest) -> MoosyncResult<()> {
        let client = self.client.lock().unwrap();
        if let Ok(resp) = api::get_current_song(GetCurrentSongRequest {}) {
            if let Some(current_song) = resp.song {
                client.set_now_playing(current_song);
            }
        }

        Ok(())
    }
}
impl Provider for LastFMExtension {
    fn scrobble(&self, req: ScrobbleRequest) -> MoosyncResult<()> {
        let client = self.client.lock().unwrap();
        if let Some(song) = req.song {
            client.scrobble(song);
        }
        Ok(())
    }
}
impl PlayerProvider for LastFMExtension {}
impl DatabaseEvents for LastFMExtension {}
impl PreferenceEvents for LastFMExtension {}
impl ContextMenu for LastFMExtension {}
impl Extension for LastFMExtension {}
impl Accounts for LastFMExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        info!("Performing account login {}", args.login_status);
        if args.login_status {
            let res = {
                let client = self.client.lock().unwrap();
                client.login()
            };
            Ok(PerformAccountLoginResponse {
                url: res,
                device_code: None,
                extra_content: None,
                webview: None,
            })
        } else {
            {
                let mut client = self.client.lock().unwrap();
                client.logout();
            }
            api::delete_secure("session")?;
            self.sync_account();
            Ok(PerformAccountLoginResponse {
                url: String::new(),
                device_code: None,
                extra_content: None,
                webview: None,
            })
        }
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        info!("Got oauth callback {:?}", req);
        {
            let mut client = self.client.lock().unwrap();
            match client.authorize(req.callback_uri) {
                Ok(s) => {
                    if let Err(e) = api::set_secure("session", &s) {
                        error!("Failed to set lastfm token in secure store {}", e);
                    }
                }
                Err(e) => {
                    error!("Error while authorizing: {}", e);
                    return Err(e);
                }
            }
        }

        self.sync_account();
        Ok(OauthCallbackResponse {
            extra_content: None,
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing LastFMExtension");

    let extension = LastFMExtension::new();
    extension.fetch_session().unwrap();
    extension.sync_account();

    register_extension(Box::new(extension)).unwrap();

    if let Err(e) = api::register_oauth(RegisterOauthRequest {
        url: "lastfmcallback".to_string(),
    }) {
        error!("Failed to register oauth callback {:?}", e);
    }

    if let Err(e) = api::register_oauth(RegisterOauthRequest {
        url: "lastfm".to_string(),
    }) {
        error!("Failed to register oauth callback {:?}", e);
    }

    info!("Initialized SampleExtension");
}

fn main() {}
