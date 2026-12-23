//! Account login/logout and live preference change handling for Subsonic.

use moosync_edk::{
    MoosyncResult,
    api::{Accounts, PreferenceEvents, register_user_preference, set_account},
    error,
    types::{
        ExtensionAccountDetail, PerformAccountLoginRequest, PerformAccountLoginResponse,
        PreferenceChangedRequest, RegisterUserPreferenceRequest, SetAccountRequest,
    },
};

use crate::SubsonicExtension;
use crate::client::ConnectError;
use crate::config::{
    ACCOUNT_COLOR, ACCOUNT_ID, ACCOUNT_NAME, MISSING_CONFIG_INSTRUCTIONS, clear_credentials,
    is_auth_pref_key, is_behavior_pref_key, status_preference_item,
};
use crate::matching::PACKAGE_NAME;

impl SubsonicExtension {
    /// Pushes the current connection and username state to Moosync's account registry.
    pub(crate) fn sync_account(&self) {
        let (logged_in, username) = {
            let session = self.session.lock().unwrap();
            (session.is_connected(), session.display_username())
        };
        if let Err(err) = set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: ACCOUNT_ID.into(),
                package_name: PACKAGE_NAME.into(),
                name: ACCOUNT_NAME.into(),
                bg_color: ACCOUNT_COLOR.into(),
                icon: String::new(),
                logged_in,
                username,
            }),
        }) {
            error!("Failed to sync Subsonic account status: {err}");
        }
    }

    /// Updates the live connection `StatusGroup` preference item in Moosync settings.
    pub(crate) fn update_status_pref(&self) {
        let item = {
            let session = self.session.lock().unwrap();
            status_preference_item(&session.status)
        };
        if let Err(err) = register_user_preference(RegisterUserPreferenceRequest {
            prefs: vec![item],
        }) {
            error!("Failed to update Subsonic status preference: {err}");
        }
    }

    /// Reconnects to the Subsonic server and synchronizes account and status preferences.
    pub(crate) fn reconnect_and_sync(&self) -> Result<(), ConnectError> {
        let result = self.session.lock().unwrap().connect();
        self.sync_account();
        self.update_status_pref();
        result
    }
}

impl PreferenceEvents for SubsonicExtension {
    /// Reconnects on credential edits or reloads streaming/scrobble/playlist settings in place.
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref) = req.preference else {
            return Ok(());
        };
        if is_auth_pref_key(&pref.key) {
            if let Err(err) = self.reconnect_and_sync() {
                error!("Subsonic reconnect after preference change failed: {err:?}");
            }
        } else if is_behavior_pref_key(&pref.key) {
            self.session.lock().unwrap().reload_behavior_settings();
        }
        Ok(())
    }
}

impl Accounts for SubsonicExtension {
    /// Authenticates or logs out the Subsonic account and returns setup instructions if needed.
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if !args.login_status {
            clear_credentials();
            self.session.lock().unwrap().disconnect();
            self.sync_account();
            self.update_status_pref();
            return Ok(PerformAccountLoginResponse {
                url: String::new(),
                device_code: None,
                extra_content: None,
                webview: None,
            });
        }

        let extra_content = match self.reconnect_and_sync() {
            Ok(()) => None,
            Err(ConnectError::Unconfigured) => Some(MISSING_CONFIG_INSTRUCTIONS.into()),
            Err(ConnectError::Failed(msg)) => Some(msg),
        };
        Ok(PerformAccountLoginResponse {
            url: String::new(),
            device_code: None,
            extra_content,
            webview: None,
        })
    }
}
