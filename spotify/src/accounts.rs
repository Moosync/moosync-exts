use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{Accounts, PreferenceEvents, is_pref_key, register_user_preference, set_account},
    error,
    types::{
        ExtensionAccountDetail, OauthCallbackRequest, OauthCallbackResponse,
        PerformAccountLoginRequest, PerformAccountLoginResponse, PreferenceChangedRequest,
        RegisterUserPreferenceRequest, SetAccountRequest,
    },
    warn,
};

use crate::SpotifyExtension;
use crate::config::{
    PREF_CLIENT_ID, PREF_CLIENT_SECRET, PREF_SOLOIST_API_KEY, PREF_SOLOIST_AUDIO_QUALITY,
    PREF_SOLOIST_WS_PORT, clear_tokens, load_soloist_api_key, load_soloist_audio_quality,
    load_soloist_port, load_spotify_config, load_tokens, save_tokens,
};
use crate::guidance::{
    MISSING_CREDENTIALS_INSTRUCTIONS, PairingOutcome, is_hash_mismatch_error,
    pairing_extra_content,
};
use crate::official_api::ApiClient;
use crate::soloist::SoloistStatus;

fn classify_soloist_error(err_msg: String) -> PairingOutcome {
    if is_hash_mismatch_error(&err_msg) {
        PairingOutcome::HashMismatch(err_msg)
    } else {
        PairingOutcome::SpawnFailed(err_msg)
    }
}

impl SpotifyExtension {
    pub(crate) fn create_client_if_possible(&mut self) {
        match load_spotify_config() {
            Ok(config) => {
                *self.api_client.lock().unwrap() = Some(ApiClient::new(config));
            }
            Err(err) => error!("Could not create api client: {}", err),
        }
    }

    pub(crate) fn refresh_api_client(&self) {
        if let Ok(config) = load_spotify_config() {
            *self.api_client.lock().unwrap() = Some(ApiClient::new(config));
            self.set_client_tokens();
        } else {
            *self.api_client.lock().unwrap() = None;
        }
    }

    pub(crate) fn set_client_tokens(&self) {
        match load_tokens() {
            Ok(tokens) => {
                let mut api_client = self.api_client.lock().unwrap();
                if let Some(client) = api_client.as_mut() {
                    block_on(client.set_tokens(tokens));
                }
            }
            Err(err) => warn!(
                "No auth tokens set. This is fine if you weren't logged in before. {}",
                err
            ),
        }
    }

    pub(crate) fn init_soloist_port(&self) {
        self.soloist_player.set_port(load_soloist_port());
    }

    pub(crate) fn init_soloist_audio_quality(&self) {
        self.soloist_player
            .set_audio_quality(load_soloist_audio_quality(), false);
    }

    pub(crate) fn is_premium(&self) -> bool {
        self.api_client
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(ApiClient::is_premium)
    }

    pub(crate) fn is_logged_in(&self) -> bool {
        self.api_client
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|client| client.get_tokens().is_some())
    }

    pub(crate) fn update_soloist_status(&self) {
        let _ = register_user_preference(RegisterUserPreferenceRequest {
            prefs: vec![self.soloist_player.status_preference_item()],
        });
    }

    pub(crate) fn ensure_soloist_pairing(&self) -> PairingOutcome {
        if !self.is_premium() {
            self.soloist_player
                .set_status(SoloistStatus::Inactive("Spotify Premium required".into()));
            return PairingOutcome::NotPremium;
        }
        let api_key = load_soloist_api_key();
        if api_key.is_empty() {
            self.soloist_player.mark_daemon_failed();
            self.soloist_player.set_status(SoloistStatus::Inactive(
                "Soloist API Key not configured".into(),
            ));
            return PairingOutcome::MissingApiKey;
        }
        if self.soloist_player.is_paired() {
            if let Err(err) = self.soloist_player.start_soloist(true, &api_key) {
                warn!("Failed to start soloist daemon: {}", err);
                let err_msg = err.to_string();
                self.soloist_player
                    .set_status(SoloistStatus::Error(err_msg.clone()));
                return classify_soloist_error(err_msg);
            }
            self.update_soloist_status();
            return PairingOutcome::AlreadyPaired;
        }
        if let Err(err) = self.soloist_player.start_pairing_mode(true, &api_key) {
            warn!("Failed to start soloist pairing mode: {}", err);
            let err_msg = err.to_string();
            self.soloist_player
                .set_status(SoloistStatus::Error(err_msg.clone()));
            return classify_soloist_error(err_msg);
        }
        self.update_soloist_status();
        PairingOutcome::Spawned
    }

    pub(crate) fn sync_account(&self) {
        let mut api_client = self.api_client.lock().unwrap();
        let mut username = None;
        let mut logged_in = false;
        if let Some(client) = api_client.as_mut()
            && client.get_tokens().is_some()
            && let Ok(name) = block_on(client.get_username())
        {
            username = name;
            logged_in = true;
        }

        let _ = set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "spotify".into(),
                package_name: "app.moosync.spotify".into(),
                name: "Spotify".into(),
                bg_color: "#07C330".into(),
                logged_in,
                icon: String::new(),
                username,
            }),
        });
    }
}

impl PreferenceEvents for SpotifyExtension {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref) = req.preference else {
            return Ok(());
        };
        if is_pref_key(&pref.key, PREF_SOLOIST_WS_PORT) {
            self.soloist_player.set_port(load_soloist_port());
            self.soloist_player.clear_runtime_failures();
            self.ensure_soloist_pairing();
            self.update_soloist_status();
        } else if is_pref_key(&pref.key, PREF_SOLOIST_API_KEY) {
            self.soloist_player.clear_runtime_failures();
            self.ensure_soloist_pairing();
            self.update_soloist_status();
        } else if is_pref_key(&pref.key, PREF_SOLOIST_AUDIO_QUALITY) {
            let quality = load_soloist_audio_quality();
            self.soloist_player.set_audio_quality(quality, true);
            let api_key = load_soloist_api_key();
            if let Err(err) = self
                .soloist_player
                .restart_or_queue_for_quality_change(self.is_premium(), &api_key)
            {
                warn!("Failed to apply soloist audio quality change: {}", err);
            }
            self.update_soloist_status();
        } else if is_pref_key(&pref.key, PREF_CLIENT_ID)
            || is_pref_key(&pref.key, PREF_CLIENT_SECRET)
        {
            self.refresh_api_client();
        }
        Ok(())
    }
}

impl Accounts for SpotifyExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if self.api_client.lock().unwrap().is_none() {
            self.refresh_api_client();
        }
        let mut guard = self.api_client.lock().unwrap();
        let Some(api_client) = guard.as_mut() else {
            let extra_content = args
                .login_status
                .then(|| MISSING_CREDENTIALS_INSTRUCTIONS.to_string());
            return Ok(PerformAccountLoginResponse {
                url: String::new(),
                device_code: None,
                extra_content,
                webview: None,
            });
        };

        if args.login_status {
            let url = api_client.login()?;
            return Ok(PerformAccountLoginResponse {
                url,
                device_code: None,
                extra_content: None,
                webview: None,
            });
        }

        api_client.logout();
        drop(guard);
        clear_tokens();
        self.sync_account();
        self.ensure_soloist_pairing();
        self.update_soloist_status();
        Ok(PerformAccountLoginResponse {
            url: String::new(),
            device_code: None,
            extra_content: None,
            webview: None,
        })
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        let mut guard = self.api_client.lock().unwrap();
        let Some(api_client) = guard.as_mut() else {
            return Err("Missing client credentials".into());
        };

        block_on(api_client.authorize(req.callback_uri))?;
        save_tokens(api_client.get_tokens());
        drop(guard);

        self.sync_account();
        self.soloist_player.clear_runtime_failures();
        let pairing_outcome = self.ensure_soloist_pairing();
        self.update_soloist_status();
        Ok(OauthCallbackResponse {
            extra_content: pairing_extra_content(&pairing_outcome),
        })
    }
}
