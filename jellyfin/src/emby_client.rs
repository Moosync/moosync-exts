use std::ops::{Deref, DerefMut};

use futures::executor::block_on;
use http::header::{ACCEPT, AUTHORIZATION, HeaderName, HeaderValue};
use jellyfin_openapi::models::MediaStreamType;
use moosync_edk::{MoosyncResult, api::parse_lrc, types::Lyrics};
use reqwest::{Request, Response};
use reqwest_middleware::{Error as MiddlewareError, Middleware, Next, Result as MiddlewareResult};
use url::Url;

use crate::jellyfin_client::{JellyfinClient, SavedSession};
use crate::mapper::{opt_slice, opt_str, strip_item_id};

const EMBY_COMMA_KEYS: &[&str] = &[
    "fields", "includeItemTypes", "excludeItemTypes", "sortBy", "sortOrder",
    "filters", "mediaTypes", "artistIds", "albumArtistIds", "albumIds",
];

pub fn rewrite_emby_path(path: &str, user_id: &str) -> Option<String> {
    if user_id.is_empty() {
        return None;
    }
    let uid = urlencoding::encode(user_id);

    if let Some(prefix) = path.strip_suffix("/Items") {
        if !prefix.contains("/Playlists/") && !prefix.contains("/Users/") {
            return Some(format!("{}/Users/{uid}/Items", prefix.trim_end_matches('/')));
        }
        return None;
    }
    if let Some(prefix) = path.strip_suffix("/UserViews") {
        return Some(format!("{}/Users/{uid}/Views", prefix.trim_end_matches('/')));
    }
    for (from, to) in [("/UserFavoriteItems/", "FavoriteItems"), ("/UserPlayedItems/", "PlayedItems")] {
        if let Some(idx) = path.rfind(from) {
            let rest = &path[idx + from.len()..];
            if !rest.is_empty() {
                return Some(format!("{}/Users/{uid}/{to}/{rest}", path[..idx].trim_end_matches('/')));
            }
        }
    }
    if let Some(idx) = path.rfind("/Items/") {
        let base = &path[..idx];
        let rest = &path[idx + "/Items/".len()..];
        if !rest.is_empty() && !rest.contains('/') && !base.contains("/Playlists/") && !base.ends_with("/Playlists") && !base.contains("/Users/") {
            return Some(format!("{}/Users/{uid}/Items/{rest}", base.trim_end_matches('/')));
        }
    }
    None
}

pub fn collapse_emby_query_params(url: &mut Url) {
    let pairs: Vec<(String, String)> = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let mut out: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    let mut changed = false;
    for (k, v) in pairs {
        if EMBY_COMMA_KEYS.iter().any(|c| c.eq_ignore_ascii_case(&k)) {
            if let Some((_, existing)) = out.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(&k)) {
                if !existing.is_empty() && !v.is_empty() {
                    existing.push(',');
                }
                existing.push_str(&v);
                changed = true;
                continue;
            }
        }
        out.push((k, v));
    }
    if changed {
        let mut q = url.query_pairs_mut();
        q.clear();
        for (k, v) in out {
            q.append_pair(&k, &v);
        }
    }
}

pub struct EmbyMiddleware {
    pub user_id: Option<String>,
    pub token: Option<String>,
    pub auth_header: String,
}

#[cfg_attr(target_arch = "wasm32", async_trait::async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait::async_trait)]
impl Middleware for EmbyMiddleware {
    async fn handle(
        &self,
        mut req: Request,
        extensions: &mut http::Extensions,
        next: Next<'_>,
    ) -> MiddlewareResult<Response> {
        let headers = req.headers_mut();
        if !headers.contains_key(ACCEPT) {
            headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        }
        if let Ok(v) = HeaderValue::from_str(&self.auth_header) {
            headers.insert(AUTHORIZATION, v);
        }
        if let Some(tok) = self.token.as_deref().filter(|t| !t.is_empty()) {
            if let Ok(v) = HeaderValue::from_str(tok) {
                headers.insert(HeaderName::from_static("x-emby-token"), v);
            }
        }
        if let Some(uid) = self.user_id.as_deref().filter(|u| !u.is_empty()) {
            let url = req.url_mut();
            if let Some(rewritten) = rewrite_emby_path(url.path(), uid) {
                url.set_path(&rewritten);
            }
            collapse_emby_query_params(url);
        }
        next.run(req, extensions).await.map_err(MiddlewareError::from)
    }
}

pub struct EmbyClient {
    inner: JellyfinClient,
}

impl EmbyClient {
    pub fn new(session: Option<SavedSession>) -> Self {
        Self { inner: JellyfinClient::new_emby(session) }
    }

    pub fn get_lyrics(&self, raw_id: &str) -> MoosyncResult<Option<Lyrics>> {
        if let Some(lyrics) = self.inner.get_lyrics(raw_id)? {
            return Ok(Some(lyrics));
        }
        let session = self.inner.require_session()?;
        let item = self.inner.get_item(&strip_item_id(raw_id))?;
        let http = reqwest::Client::new();
        for source in opt_slice(&item.media_sources) {
            for stream in opt_slice(&source.media_streams) {
                let codec = opt_str(&stream.codec).unwrap_or("").to_ascii_lowercase();
                if stream.r#type != Some(MediaStreamType::Lyric) && !matches!(codec.as_str(), "lrc" | "txt" | "srt") {
                    continue;
                }
                let Some(url) = opt_str(&stream.delivery_url) else { continue };
                let full = if url.starts_with("http") { url.to_string() } else { format!("{}{url}", session.server_url.trim_end_matches('/')) };
                if let Ok(resp) = block_on(http.get(full).header("X-Emby-Token", &session.access_token).send()) {
                    if resp.status().is_success() {
                        if let Ok(text) = block_on(resp.text()) {
                            if let Ok(parsed) = parse_lrc(&text) {
                                if !parsed.lines.is_empty() {
                                    return Ok(Some(parsed));
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(None)
    }
}

impl Deref for EmbyClient {
    type Target = JellyfinClient;
    fn deref(&self) -> &Self::Target { &self.inner }
}

impl DerefMut for EmbyClient {
    fn deref_mut(&mut self) -> &mut Self::Target { &mut self.inner }
}
