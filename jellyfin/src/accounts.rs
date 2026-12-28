//! Account authentication and preference-change handling for Jellyfin/Emby.

use moosync_edk::{
    MoosyncResult,
    api::{Accounts, PreferenceEvents, is_pref_key},
    types::{
        OauthCallbackRequest, OauthCallbackResponse, PerformAccountLoginRequest,
        PerformAccountLoginResponse, PreferenceChangedRequest,
    },
};

use crate::JellyfinExtension;
use crate::config::{RELEVANT_PREFS, load_settings, save_session};
use crate::jellyfin_client::is_emby_product;

impl Accounts for JellyfinExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if !args.login_status {
            {
                let mut client = self.client.lock().unwrap();
                client.logout();
                client.is_emby = false;
            }
            save_session(None);
            self.sync_account();
            self.update_status_and_libraries();
            return Ok(PerformAccountLoginResponse::default());
        }

        let settings = load_settings();
        self.state.lock().unwrap().settings = settings.clone();
        if settings.server_url.trim().is_empty() {
            return Ok(PerformAccountLoginResponse {
                extra_content: Some("### Configure Jellyfin / Emby Server\n\nEnter your **Server URL** and credentials (or leave Password/API Key blank for Jellyfin Quick Connect).".to_string()),
                ..Default::default()
            });
        }

        let info = self.client.lock().unwrap().get_public_info(&settings.server_url)?;
        self.client.lock().unwrap().is_emby = is_emby_product(&info);

        if !settings.api_key.trim().is_empty() {
            self.client.lock().unwrap().login_api_key(
                &settings.server_url,
                &info,
                settings.api_key.trim(),
                settings.username.trim(),
            )?;
            self.finish_login();
            return Ok(PerformAccountLoginResponse {
                extra_content: Some("### Connected via API Key\n\nYou are signed in to your server.".to_string()),
                ..Default::default()
            });
        }
        if !settings.username.trim().is_empty() && !settings.password.is_empty() {
            self.client.lock().unwrap().login_password(
                &settings.server_url,
                &info,
                settings.username.trim(),
                &settings.password,
            )?;
            self.finish_login();
            return Ok(PerformAccountLoginResponse {
                extra_content: Some("### Connected\n\nSigned in successfully with username and password.".to_string()),
                ..Default::default()
            });
        }
        match self
            .client
            .lock()
            .unwrap()
            .start_quick_connect(&settings.server_url, &info)
        {
            Ok((url, code)) => Ok(PerformAccountLoginResponse {
                url,
                device_code: Some(code),
                ..Default::default()
            }),
            Err(_) => Ok(PerformAccountLoginResponse {
                extra_content: Some("### Credentials Required\n\nQuick Connect is not available. Enter your **Username** and **Password**, or an **API Key**.".to_string()),
                ..Default::default()
            }),
        }
    }

    fn oauth_callback(&self, _req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        {
            let mut client = self.client.lock().unwrap();
            client.is_emby = false;
            client.complete_quick_connect()?;
        }
        self.finish_login();
        Ok(OauthCallbackResponse { extra_content: None })
    }
}

impl PreferenceEvents for JellyfinExtension {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref) = req.preference else {
            return Ok(());
        };
        if !RELEVANT_PREFS.iter().any(|k| is_pref_key(&pref.key, k)) {
            return Ok(());
        }

        let settings = load_settings();
        let server_changed = {
            let client = self.client.lock().unwrap();
            client.session.as_ref().is_some_and(|s| {
                !settings.server_url.trim().is_empty()
                    && s.server_url.trim_end_matches('/')
                        != settings.server_url.trim().trim_end_matches('/')
            })
        };
        self.state.lock().unwrap().settings = settings;
        if server_changed {
            {
                let mut client = self.client.lock().unwrap();
                client.session = None;
                client.libraries.clear();
            }
            save_session(None);
            self.sync_account();
        }
        self.update_status_and_libraries();
        Ok(())
    }
}
