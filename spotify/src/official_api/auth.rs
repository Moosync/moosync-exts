use std::collections::HashSet;

use chrono::{DateTime, TimeDelta, Utc};
use moosync_edk::{api::system_time, info, types::SystemTimeRequest};
use oauth2::{
    AuthUrl, AuthorizationCode, Client, ClientId, ClientSecret, CsrfToken, EmptyExtraTokenFields,
    EndpointNotSet, EndpointSet, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl,
    RevocationErrorResponseType, Scope, StandardErrorResponse, StandardRevocableToken,
    StandardTokenIntrospectionResponse, StandardTokenResponse, TokenResponse, TokenUrl,
    basic::{BasicClient, BasicErrorResponseType, BasicTokenType},
};
use reqwest::ClientBuilder;
use rspotify::{AuthCodePkceSpotify, Credentials, Token};
use serde::{Deserialize, Serialize};
use url::Url;

use super::{ApiClient, OfficialApiResult};

const SPOTIFY_AUTH_URL: &str = "https://accounts.spotify.com/authorize";
const SPOTIFY_TOKEN_URL: &str = "https://accounts.spotify.com/api/token";

pub type OAuth2Client = Client<
    StandardErrorResponse<BasicErrorResponseType>,
    StandardTokenResponse<EmptyExtraTokenFields, BasicTokenType>,
    StandardTokenIntrospectionResponse<EmptyExtraTokenFields, BasicTokenType>,
    StandardRevocableToken,
    StandardErrorResponse<RevocationErrorResponseType>,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
>;

#[derive(Debug, Clone, Default)]
pub(crate) struct SpotifyConfig {
    pub(crate) client_secret: String,
    pub(crate) client_id: String,
    pub(crate) redirect_uri: &'static str,
    pub(crate) scopes: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenHolder {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
    pub expires_at: i64,
    pub scope: Option<String>,
}

pub(crate) fn extract_auth_code(input: &str) -> Result<String, String> {
    let looks_like_url = input.contains('?')
        || input.contains("code=")
        || input.contains('&')
        || input.starts_with("http")
        || input.starts_with("moosync://");
    if !looks_like_url {
        return Ok(input.to_string());
    }

    let url_str = if input.starts_with("http") || input.starts_with("moosync://") {
        input.to_string()
    } else if input.starts_with('?') {
        format!("https://moosync.app/{input}")
    } else if input.contains("code=") {
        format!("https://moosync.app/?{input}")
    } else {
        format!("https://moosync.app/?code={input}")
    };

    let url = Url::parse(&url_str).map_err(|e| e.to_string())?;
    url.query_pairs()
        .find(|(key, _)| key == "code")
        .map(|(_, value)| value.to_string())
        .ok_or_else(|| "Code not found in URL".to_string())
}

impl ApiClient {
    pub async fn set_tokens(&mut self, tokens: Option<TokenHolder>) {
        self.tokens = tokens.clone();
        self.api_client.creds =
            Credentials::new(&self.config.client_id, &self.config.client_secret);
        self.api_client.config.token_refreshing = true;
        if let Some(token_holder) = tokens {
            let mut api_client_tokens = self.api_client.token.lock().await.unwrap();
            let expires_at_dt = DateTime::<Utc>::from_timestamp_millis(token_holder.expires_at)
                .ok_or("Invalid timestamp")
                .unwrap();
            *api_client_tokens = Some(Token {
                access_token: token_holder.access_token,
                expires_in: TimeDelta::seconds(token_holder.expires_in as i64),
                expires_at: Some(expires_at_dt),
                refresh_token: Some(token_holder.refresh_token),
                scopes: HashSet::from_iter(self.config.scopes.iter().map(|v| v.to_string())),
            });
        }
    }

    pub fn get_tokens(&self) -> Option<TokenHolder> {
        self.tokens.clone()
    }

    fn get_oauth_client(&self) -> OAuth2Client {
        let auth_url = AuthUrl::new(SPOTIFY_AUTH_URL.to_string()).expect("Invalid auth URL");
        let token_url = TokenUrl::new(SPOTIFY_TOKEN_URL.to_string()).expect("Invalid token URL");
        let redirect_url =
            RedirectUrl::new(self.config.redirect_uri.to_string()).expect("Invalid redirect URI");

        let mut client = BasicClient::new(ClientId::new(self.config.client_id.clone()))
            .set_auth_uri(auth_url)
            .set_token_uri(token_url)
            .set_redirect_uri(redirect_url);

        if !self.config.client_secret.is_empty() {
            client = client.set_client_secret(ClientSecret::new(self.config.client_secret.clone()));
        }

        client
    }

    pub fn login(&mut self) -> OfficialApiResult<String> {
        let client = self.get_oauth_client();
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
        let (auth_url, csrf_token) = client
            .authorize_url(CsrfToken::new_random)
            .add_scopes(self.config.scopes.iter().map(|s| Scope::new(s.to_string())))
            .set_pkce_challenge(pkce_challenge)
            .url();

        self.verifier = Some((client, pkce_verifier, csrf_token));
        Ok(auth_url.to_string())
    }

    pub fn logout(&mut self) {
        self.tokens = None;
        self.verifier = None;
        self.api_client = AuthCodePkceSpotify::default();
    }

    pub async fn authorize(&mut self, code: String) -> OfficialApiResult<()> {
        let code_val = extract_auth_code(&code)?;
        info!("Got code {}", code_val);

        let (client, verifier) = match self.verifier.as_ref() {
            Some((c, v, _)) => (c.clone(), Some(PkceCodeVerifier::new(v.secret().clone()))),
            None => (self.get_oauth_client(), None),
        };

        let http_client = ClientBuilder::new().build().map_err(|e| e.to_string())?;
        let mut req_builder = client.exchange_code(AuthorizationCode::new(code_val));
        if let Some(verifier) = verifier {
            req_builder = req_builder.set_pkce_verifier(verifier);
        }

        let res = req_builder
            .request_async(&http_client)
            .await
            .map_err(|e| format!("Token exchange failed: {e}"))?;
        self.verifier = None;

        let refresh_token = res
            .refresh_token()
            .map(|r| r.secret().clone())
            .unwrap_or_default();
        let expires_in_sec = res.expires_in().map(|d| d.as_secs()).unwrap_or(3600);
        let now_sec = system_time(SystemTimeRequest {})
            .map(|r| r.timestamp)
            .unwrap_or(0);
        let expires_at_ms = (now_sec + expires_in_sec) * 1000;

        let token_holder = TokenHolder {
            access_token: res.access_token().secret().clone(),
            refresh_token: refresh_token.clone(),
            expires_in: expires_in_sec,
            expires_at: expires_at_ms as i64,
            scope: None,
        };

        self.tokens = Some(token_holder.clone());
        info!("Got tokens {:?}", self.tokens);

        let expires_at_dt = DateTime::<Utc>::from_timestamp_millis(token_holder.expires_at)
            .ok_or("Invalid timestamp")?;
        self.api_client = AuthCodePkceSpotify::from_token(Token {
            access_token: token_holder.access_token,
            expires_in: TimeDelta::seconds(token_holder.expires_in as i64),
            expires_at: Some(expires_at_dt),
            refresh_token: Some(token_holder.refresh_token),
            scopes: HashSet::from_iter(self.config.scopes.iter().map(|v| v.to_string())),
        });
        self.api_client.config.token_refreshing = true;

        Ok(())
    }
}
