//! Account login, WebView identity cookie capture, and preference handling for Bandcamp.

use moosync_edk::{
    MoosyncResult,
    api::{Accounts, PreferenceEvents, set_account},
    error,
    types::{
        CapturedWebviewKey, ExtensionAccountDetail, OauthCallbackRequest, OauthCallbackResponse,
        PerformAccountLoginRequest, PerformAccountLoginResponse, PreferenceChangedRequest,
        SetAccountRequest, WebviewKeySelector, WebviewLoginConfig, WebviewStorageKind,
    },
};

use crate::BandcampExtension;
use moosync_edk::{api::from_proto_struct, serde_json::Value as JsonValue};
use crate::config::{
    ACCOUNT_COLOR, ACCOUNT_ID, ACCOUNT_NAME, BANDCAMP_LOGIN_URL, BANDCAMP_ORIGIN,
    IDENTITY_COOKIE_NAME, PREF_IDENTITY_COOKIE, clear_identity_cookie, is_pref_key,
    save_identity_cookie,
};
use crate::fan_api::verify_identity;
use crate::matching::PACKAGE_NAME;
use crate::url_parser::extract_identity_cookie;

fn extract_captured_identity_cookie(captured: &[CapturedWebviewKey]) -> Option<String> {
    captured
        .iter()
        .rev()
        .find(|entry| {
            entry.storage == WebviewStorageKind::WebviewStorageCookie as i32
                && entry.key == IDENTITY_COOKIE_NAME
                && !entry.value.trim().is_empty()
        })
        .map(|entry| entry.value.trim().to_string())
}

impl BandcampExtension {
    pub(crate) fn sync_account(&self) {
        let identity = self.identity.lock().unwrap().clone();
        let (logged_in, username) = match identity {
            Some(ref info) => (true, Some(info.username.clone())),
            None => (false, None),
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
            error!("Failed to sync Bandcamp account: {err}");
        }
    }

    pub(crate) fn apply_identity_cookie(&self, raw: &str) -> MoosyncResult<()> {
        let cookie = extract_identity_cookie(raw)
            .ok_or("No valid Bandcamp identity cookie found")?;
        let fan = verify_identity(&self.client, &cookie)?;
        save_identity_cookie(Some(&cookie))?;
        *self.cookie.lock().unwrap() = Some(cookie);
        *self.identity.lock().unwrap() = Some(fan);
        self.sync_account();
        Ok(())
    }
}

impl PreferenceEvents for BandcampExtension {
    fn preference_changed(&self, req: PreferenceChangedRequest) -> MoosyncResult<()> {
        let Some(pref) = req.preference else {
            return Ok(());
        };
        if !is_pref_key(&pref.key, PREF_IDENTITY_COOKIE) {
            return Ok(());
        }
        let Some(st) = pref.value else {
            return Ok(());
        };
        let Ok(value) = from_proto_struct::<JsonValue>(st) else {
            return Ok(());
        };
        let raw_cookie = value
            .get("value")
            .or_else(|| value.get(PREF_IDENTITY_COOKIE))
            .and_then(|v| v.as_str())
            .or_else(|| value.as_str());
        if let Some(raw) = raw_cookie {
            if raw.trim().is_empty() {
                clear_identity_cookie();
                *self.cookie.lock().unwrap() = None;
                *self.identity.lock().unwrap() = None;
                self.sync_account();
            } else {
                self.apply_identity_cookie(raw)?;
            }
        }
        Ok(())
    }
}

impl Accounts for BandcampExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        if args.login_status {
            return Ok(PerformAccountLoginResponse {
                url: BANDCAMP_LOGIN_URL.into(),
                device_code: None,
                extra_content: None,
                webview: Some(WebviewLoginConfig {
                    completion_url_prefix: None,
                    keys: vec![WebviewKeySelector {
                        storage: WebviewStorageKind::WebviewStorageCookie as i32,
                        origin: BANDCAMP_ORIGIN.into(),
                        key: IDENTITY_COOKIE_NAME.into(),
                        database: None,
                        store: None,
                    }],
                    auto_complete_on_keys: Some(true),
                    user_agent: None,
                }),
            });
        }

        clear_identity_cookie();
        *self.cookie.lock().unwrap() = None;
        *self.identity.lock().unwrap() = None;
        self.wishlist_ids.lock().unwrap().clear();
        self.sync_account();
        Ok(PerformAccountLoginResponse::default())
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        let cookie = extract_captured_identity_cookie(&req.captured_keys)
            .or_else(|| extract_identity_cookie(&req.callback_uri))
            .ok_or("Bandcamp login did not capture the identity cookie")?;
        self.apply_identity_cookie(&cookie)?;
        Ok(OauthCallbackResponse {
            extra_content: None,
        })
    }
}
