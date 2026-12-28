//! TIDAL v1 OAuth 2.0 Device Code authentication and session synchronization.

use std::sync::{Arc, Mutex};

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
    ACCOUNT_COLOR, ACCOUNT_ID, ACCOUNT_NAME, StoredSession, load_or_fetch_credentials,
    load_pending_device_code, save_pending_device_code, save_session,
};
use crate::credentials::OAuthClientCredentials;
use crate::matching::PACKAGE_NAME;

pub fn build_client(
    creds: &OAuthClientCredentials,
    session_store: Arc<Mutex<Option<StoredSession>>>,
) -> TidalClient {
    let client_id = creds.client_id.clone();
    let client_secret = creds.client_secret.clone();
    TidalClient::new(client_id.clone())
        .with_client_secret(client_secret.clone())
        .with_authz_refresh_callback(move |new_authz| {
            let existing_username = session_store
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|s| s.username.clone());
            let updated = StoredSession::from_authz(
                &new_authz,
                existing_username,
                Some(client_id.clone()),
                Some(client_secret.clone()),
            );
            save_session(Some(&updated));
            *session_store.lock().unwrap() = Some(updated);
        })
}

impl TidalExtension {
    pub(crate) fn resolve_credentials(&self, force_refresh: bool) -> OAuthClientCredentials {
        let fetched = load_or_fetch_credentials(force_refresh);
        let changed = {
            let mut state = self.state.lock().unwrap();
            if state.credentials != fetched {
                state.credentials = fetched.clone();
                true
            } else {
                false
            }
        };
        if changed {
            let current_authz = self.session.lock().unwrap().as_ref().map(StoredSession::to_authz);
            let new_client = match current_authz {
                Some(authz) => build_client(&fetched, Arc::clone(&self.session)).with_authz(authz),
                None => build_client(&fetched, Arc::clone(&self.session)),
            };
            *self.client.lock().unwrap() = new_client;
        }
        fetched
    }

    pub(crate) fn sync_account(&self) {
        let session = self.session.lock().unwrap().clone();
        let (logged_in, username) = match session {
            Some(ref s) if s.user_id.is_some() => (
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
        self.resolve_credentials(false);
        let first_err = {
            let client = self.client.lock().unwrap();
            block_on(client.client_credentials()).err()
        };
        if first_err.is_some() {
            self.resolve_credentials(true);
            let client = self.client.lock().unwrap();
            let _ = block_on(client.client_credentials());
        }
    }
}

impl Accounts for TidalExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if args.login_status {
            self.resolve_credentials(false);
            let first = {
                let client = self.client.lock().unwrap();
                block_on(client.device_authorization())
            };
            let resp = match first {
                Ok(resp) => resp,
                Err(_) => {
                    self.resolve_credentials(true);
                    let client = self.client.lock().unwrap();
                    block_on(client.device_authorization())
                        .map_err(|e| format!("TIDAL device authorization failed: {e}"))?
                }
            };
            self.state.lock().unwrap().pending_device_code = Some(resp.device_code.clone());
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
        let creds = {
            let mut state = self.state.lock().unwrap();
            state.pending_device_code = None;
            state.favorite_ids.clear();
            state.credentials.clone()
        };
        *self.client.lock().unwrap() = build_client(&creds, Arc::clone(&self.session));
        self.sync_account();
        Ok(PerformAccountLoginResponse::default())
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        let (device_code, creds) = {
            let state = self.state.lock().unwrap();
            let code = state
                .pending_device_code
                .clone()
                .or_else(load_pending_device_code)
                .or_else(|| {
                    let trimmed = req.callback_uri.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                })
                .ok_or("No pending TIDAL device authorization found")?;
            (code, state.credentials.clone())
        };

        let authz_token = {
            let client = self.client.lock().unwrap();
            block_on(client.authorize(&device_code, &creds.client_secret))
                .map_err(|e| format!("TIDAL device authorization exchange failed: {e}"))?
        };
        let session = StoredSession::from_authz(
            &authz_token.authz(),
            Some(authz_token.user.username.clone()).filter(|u| !u.is_empty()),
            Some(creds.client_id),
            Some(creds.client_secret),
        );
        save_session(Some(&session));
        save_pending_device_code(None);
        self.state.lock().unwrap().pending_device_code = None;
        *self.session.lock().unwrap() = Some(session);
        self.sync_account();
        Ok(OauthCallbackResponse {
            extra_content: None,
        })
    }
}
