//! TIDAL v1 OAuth 2.0 Device Code authentication and session synchronization.

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{Accounts, set_account},
    error,
    types::{
        ExtensionAccountDetail, OauthCallbackRequest, OauthCallbackResponse,
        PerformAccountLoginRequest, PerformAccountLoginResponse, SetAccountRequest,
    },
};
use tidalrs::TidalClient;

use crate::TidalExtension;
use crate::config::{
    ACCOUNT_COLOR, ACCOUNT_ID, ACCOUNT_NAME, StoredSession, device_client_id,
    device_client_secret, load_pending_device_code, save_pending_device_code, save_session,
};
use crate::matching::PACKAGE_NAME;

pub fn build_client() -> TidalClient {
    let client_id = device_client_id();
    let client_secret = device_client_secret();
    TidalClient::new(client_id)
        .with_client_secret(client_secret)
        .with_authz_refresh_callback(|new_authz| {
            save_session(Some(&StoredSession {
                authz: new_authz.clone(),
                username: None,
            }));
        })
}

impl TidalExtension {
    pub(crate) fn sync_account(&self) {
        let session = self.session.lock().unwrap().clone();
        let (logged_in, username) = match session {
            Some(ref s) if s.authz.user_id.is_some() => (
                true,
                s.username.clone().or_else(|| Some("TIDAL User".into())),
            ),
            _ => (false, None),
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
            error!("Failed to sync TIDAL account: {err}");
        }
    }

    pub(crate) fn ensure_catalog_auth(&self) {
        if self.session.lock().unwrap().is_some() {
            return;
        }
        let client = self.client.lock().unwrap();
        let _ = block_on(client.client_credentials());
    }
}

impl Accounts for TidalExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if args.login_status {
            let resp = {
                let client = self.client.lock().unwrap();
                block_on(client.device_authorization())
                    .map_err(|e| format!("TIDAL device authorization failed: {e}"))?
            };
            *self.pending_device_code.lock().unwrap() = Some(resp.device_code.clone());
            save_pending_device_code(Some(&resp.device_code));
            return Ok(PerformAccountLoginResponse {
                url: resp.url,
                device_code: Some(resp.user_code),
                extra_content: None,
                webview: None,
            });
        }

        save_session(None);
        save_pending_device_code(None);
        *self.session.lock().unwrap() = None;
        *self.pending_device_code.lock().unwrap() = None;
        self.favorite_ids.lock().unwrap().clear();
        *self.client.lock().unwrap() = build_client();
        self.sync_account();
        Ok(PerformAccountLoginResponse::default())
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        let device_code = self
            .pending_device_code
            .lock()
            .unwrap()
            .clone()
            .or_else(load_pending_device_code)
            .or_else(|| {
                let trimmed = req.callback_uri.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            })
            .ok_or("No pending TIDAL device authorization found")?;

        let secret = device_client_secret();
        let authz_token = {
            let client = self.client.lock().unwrap();
            block_on(client.authorize(&device_code, &secret))
                .map_err(|e| format!("TIDAL device authorization exchange failed: {e}"))?
        };
        let session = StoredSession {
            authz: authz_token.authz(),
            username: Some(authz_token.user.username.clone()).filter(|u| !u.is_empty()),
        };
        save_session(Some(&session));
        save_pending_device_code(None);
        *self.pending_device_code.lock().unwrap() = None;
        *self.session.lock().unwrap() = Some(session);
        self.sync_account();
        Ok(OauthCallbackResponse {
            extra_content: None,
        })
    }
}
