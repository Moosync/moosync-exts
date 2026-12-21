use std::collections::HashMap;

use chrono::Utc;
use moosync_edk::cache::{get_cache, set_cache_with_ttl};
use serde::{Deserialize, Serialize};

use crate::errors::SpotApiError;

use super::SpotApi;
use super::helpers::{
    decode_totp_secret, extract_query_hashes, extract_search_chunk_url, extract_totp_secret,
    extract_web_player_js_url, generate_totp_at,
};
use super::models::{
    ClientData, ClientTokenRequest, ClientTokenResponse, JsSdkData, OpenTokenResponse,
};

pub(super) const CHROME_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const WEB_SESSION_CACHE_KEY: &str = "spotapi:web_session";
const OPEN_SPOTIFY_URL: &str = "https://open.spotify.com/";
const CLIENT_TOKEN_URL: &str = "https://clienttoken.spotify.com/v1/clienttoken";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct WebPlayerSession {
    pub(super) access_token: String,
    client_id: String,
    pub(super) client_token: String,
    expires_at_ms: i64,
    #[serde(default)]
    hashes: HashMap<String, String>,
    #[serde(default)]
    search_chunk_url: Option<String>,
}

impl SpotApi {
    pub(super) fn clear_session(&self) {
        if let Ok(mut guard) = self.session.lock() {
            *guard = None;
        }
    }

    pub(super) fn save_session(&self, session: &WebPlayerSession) {
        let now_ms = Utc::now().timestamp_millis();
        if let Ok(mut guard) = self.session.lock() {
            *guard = Some(session.clone());
        }
        let ttl_secs = ((session.expires_at_ms - now_ms) / 1000).max(60) as u64;
        if let Ok(serialized) = serde_json::to_string(session) {
            let _ = set_cache_with_ttl(WEB_SESSION_CACHE_KEY, &serialized, Some(ttl_secs));
        }
    }

    pub(super) async fn ensure_session(&self) -> Result<WebPlayerSession, SpotApiError> {
        let now_ms = Utc::now().timestamp_millis();
        if let Ok(guard) = self.session.lock()
            && let Some(cached) = guard.as_ref()
            && cached.expires_at_ms > now_ms + 30_000
        {
            return Ok(cached.clone());
        }

        if let Ok(Some(cached_json)) = get_cache::<String>(WEB_SESSION_CACHE_KEY)
            && let Ok(cached) = serde_json::from_str::<WebPlayerSession>(&cached_json)
            && cached.expires_at_ms > now_ms + 30_000
        {
            if let Ok(mut guard) = self.session.lock() {
                *guard = Some(cached.clone());
            }
            return Ok(cached);
        }

        let html = self
            .http
            .get(OPEN_SPOTIFY_URL)
            .header("User-Agent", CHROME_USER_AGENT)
            .header("Accept", "text/html")
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;

        let js_url = extract_web_player_js_url(&html).ok_or_else(|| {
            SpotApiError::BundleParse("Could not find web-player bundle URL".into())
        })?;
        let js_bundle = self
            .http
            .get(&js_url)
            .header("User-Agent", CHROME_USER_AGENT)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;

        let (secret, version) = extract_totp_secret(&js_bundle)
            .ok_or_else(|| SpotApiError::BundleParse("Could not extract TOTP secret".into()))?;
        let hashes = extract_query_hashes(&js_bundle);
        let search_chunk_url = extract_search_chunk_url(&js_bundle);
        let key_bytes = decode_totp_secret(&secret);
        let now_secs = Utc::now().timestamp().max(0) as u64;
        let totp = generate_totp_at(&key_bytes, now_secs).map_err(SpotApiError::Totp)?;

        let token_url = format!(
            "{OPEN_SPOTIFY_URL}api/token?reason=init&productType=web-player&totp={totp}&totpServer={totp}&totpVer={version}"
        );
        let token_res: OpenTokenResponse = self
            .http
            .get(&token_url)
            .header("User-Agent", CHROME_USER_AGENT)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let ct_body = ClientTokenRequest {
            client_data: ClientData {
                client_version: "1.2.0",
                client_id: &token_res.client_id,
                js_sdk_data: JsSdkData {
                    device_brand: "unknown",
                    device_model: "unknown",
                    os: "linux",
                    os_version: "unknown",
                    device_id: "1234567890",
                },
            },
        };
        let ct_res: ClientTokenResponse = self
            .http
            .post(CLIENT_TOKEN_URL)
            .header("User-Agent", CHROME_USER_AGENT)
            .header("Accept", "application/json")
            .json(&ct_body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let session = WebPlayerSession {
            access_token: token_res.access_token,
            client_id: token_res.client_id,
            client_token: ct_res.granted_token.token,
            expires_at_ms: token_res.expires_at_ms,
            hashes,
            search_chunk_url,
        };
        self.save_session(&session);
        Ok(session)
    }

    pub(super) async fn ensure_operation_hash(
        &self,
        operation: &'static str,
    ) -> Result<(WebPlayerSession, String), SpotApiError> {
        let mut session = self.ensure_session().await?;
        if let Some(hash) = session.hashes.get(operation) {
            return Ok((session.clone(), hash.clone()));
        }

        if operation == "searchDesktop"
            && let Some(chunk_url) = session.search_chunk_url.clone()
        {
            let chunk_js = self
                .http
                .get(&chunk_url)
                .header("User-Agent", CHROME_USER_AGENT)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;

            session.hashes.extend(extract_query_hashes(&chunk_js));
            self.save_session(&session);
            if let Some(hash) = session.hashes.get(operation) {
                return Ok((session.clone(), hash.clone()));
            }
        }

        Err(SpotApiError::MissingHash(operation))
    }
}
