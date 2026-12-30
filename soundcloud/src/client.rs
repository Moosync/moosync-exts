use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{self},
    http::{self, HttpRequest, HttpResponse},
    types::WidevineConfig,
    warn,
};
use regex::Regex;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::auth::{
    OAUTH_REFRESH_TOKEN_KEY, OAUTH_TOKEN_KEY, build_auth_header, build_refresh_token_body,
    extract_jwt_client_id,
};
use crate::drm::{
    build_widevine_license_url, extract_widevine_pssh_uri, pssh_box_from_uri,
    resolve_master_playlist_variant,
};
use crate::models::{
    API_BASE, SC_APPLICATION_ID, SOUNDCLOUD_HOME, SOUNDCLOUD_ORIGIN, SOUNDCLOUD_REFRESH_URL,
    ScChartItem, ScLibraryItem, ScMediaUrlResponse, ScPaginatedResponse, ScPlaylist,
    ScTokenRefreshResponse, ScTrack, ScTrackLike, ScTranscoding, ScUser, WIDEVINE_LICENSE_URL,
    append_query_params, effective_duration_ms, extract_asset_urls, extract_client_id,
    is_blocked_track, is_ctr_drm_transcoding, is_playable_in_search, is_snipped_track,
    ranked_playable_transcodings, select_unencrypted_transcoding,
};
use crate::url_parser::{is_short_link, normalize_soundcloud_url};

static CANONICAL_URL_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<link[^>]+rel=["']canonical["'][^>]+href=["']([^"']+)["']"#).unwrap());
static OG_URL_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<meta[^>]+property=["']og:url["'][^>]+content=["']([^"']+)["']"#).unwrap());

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn webview_user_agent() -> &'static str {
    USER_AGENT
}

pub struct SearchResults {
    pub tracks: Vec<ScTrack>,
    pub artists: Vec<ScUser>,
    pub albums: Vec<ScPlaylist>,
    pub playlists: Vec<ScPlaylist>,
}

pub struct ResolvedPlayback {
    pub url: String,
    pub duration_ms: u64,
    pub widevine: Option<WidevineConfig>,
}

pub struct SoundcloudClient {
    client_id: Mutex<Option<String>>,
    oauth_token: Mutex<Option<String>>,
    refresh_token: Mutex<Option<String>>,
    cached_user_id: Mutex<Option<i64>>,
}

impl SoundcloudClient {
    pub fn new(oauth_token: Option<String>, refresh_token: Option<String>) -> Self {
        Self {
            client_id: Mutex::new(None),
            oauth_token: Mutex::new(clean_opt(oauth_token)),
            refresh_token: Mutex::new(clean_opt(refresh_token)),
            cached_user_id: Mutex::new(None),
        }
    }

    pub fn set_tokens(&self, oauth_token: Option<String>, refresh_token: Option<String>) {
        *self.oauth_token.lock().unwrap() = clean_opt(oauth_token);
        *self.refresh_token.lock().unwrap() = clean_opt(refresh_token);
        *self.cached_user_id.lock().unwrap() = None;
    }

    pub fn has_auth(&self) -> bool {
        self.oauth_token.lock().unwrap().is_some()
    }

    pub fn current_tokens(&self) -> (Option<String>, Option<String>) {
        (
            self.oauth_token.lock().unwrap().clone(),
            self.refresh_token.lock().unwrap().clone(),
        )
    }

    fn build_public_headers(&self) -> HashMap<String, String> {
        HashMap::from([("User-Agent".to_string(), USER_AGENT.to_string())])
    }

    fn build_api_headers(&self) -> HashMap<String, String> {
        let mut headers = self.build_public_headers();
        if let Some(ref token) = *self.oauth_token.lock().unwrap() {
            headers.insert("Authorization".to_string(), build_auth_header(token));
        }
        headers
    }

    fn clear_client_id(&self) {
        *self.client_id.lock().unwrap() = None;
    }

    pub fn get_client_id(&self) -> MoosyncResult<String> {
        if let Some(ref cached) = *self.client_id.lock().unwrap() {
            return Ok(cached.clone());
        }

        let headers = self.build_public_headers();
        let home_resp = http::get(SOUNDCLOUD_HOME, Some(&headers))?;
        if !home_resp.is_success() {
            return Err(MoosyncError::String(format!(
                "Failed to fetch SoundCloud homepage: HTTP {}",
                home_resp.status_code
            )));
        }
        let html = home_resp
            .text()
            .map_err(|err| MoosyncError::String(format!("Invalid UTF-8 homepage: {err}")))?;
        let asset_urls = extract_asset_urls(&html);
        if asset_urls.is_empty() {
            return Err(MoosyncError::String(
                "No SoundCloud asset JS URLs found".to_string(),
            ));
        }

        for asset_url in asset_urls.into_iter().rev() {
            let resp = match http::get(&asset_url, Some(&headers)) {
                Ok(r) if r.is_success() => r,
                _ => continue,
            };
            let Ok(js) = resp.text() else {
                continue;
            };
            if let Some(client_id) = extract_client_id(&js) {
                *self.client_id.lock().unwrap() = Some(client_id.clone());
                return Ok(client_id);
            }
        }

        Err(MoosyncError::String(
            "Could not extract SoundCloud client_id from asset scripts".to_string(),
        ))
    }

    fn api_get_raw(&self, url: &str) -> MoosyncResult<HttpResponse> {
        let headers = self.build_api_headers();
        http::get(url, Some(&headers))
    }

    fn try_refresh_session(&self) -> bool {
        let (oauth_token, refresh_token) = self.current_tokens();
        let (Some(current_oauth), Some(current_refresh)) = (oauth_token, refresh_token) else {
            return false;
        };

        let Some(client_id) =
            extract_jwt_client_id(&current_oauth).or_else(|| self.get_client_id().ok())
        else {
            warn!("SoundCloud token refresh skipped: unable to determine client_id");
            return false;
        };

        let body = build_refresh_token_body(&client_id, &current_refresh);
        let req = HttpRequest::post(SOUNDCLOUD_REFRESH_URL)
            .header("User-Agent", USER_AGENT)
            .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
            .header("Accept", "application/json")
            .body(body.into_bytes());

        let resp = match http::request(&req) {
            Ok(r) if r.is_success() => r,
            Ok(r) => {
                warn!("SoundCloud token refresh returned HTTP {}", r.status_code);
                return false;
            }
            Err(err) => {
                warn!("SoundCloud token refresh request failed: {err:?}");
                return false;
            }
        };

        let parsed = match serde_json::from_slice::<ScTokenRefreshResponse>(&resp.body) {
            Ok(data) => data,
            Err(err) => {
                warn!("Failed to parse SoundCloud token refresh response: {err}");
                return false;
            }
        };

        let Some(refreshed_oauth) = clean_opt(parsed.access_token) else {
            warn!("SoundCloud token refresh response did not contain a new access_token");
            return false;
        };
        let persisted_refresh = clean_opt(parsed.refresh_token).unwrap_or(current_refresh);

        persist_secure_string(OAUTH_TOKEN_KEY, Some(&refreshed_oauth));
        persist_secure_string(OAUTH_REFRESH_TOKEN_KEY, Some(&persisted_refresh));
        self.set_tokens(Some(refreshed_oauth), Some(persisted_refresh));
        true
    }

    fn api_get_with_retry<T: DeserializeOwned>(
        &self,
        base_url: &str,
        params: &[(&str, &str)],
    ) -> MoosyncResult<T> {
        let client_id = self.get_client_id()?;
        let url = build_api_url(base_url, params, &client_id)?;
        let mut resp = self.api_get_raw(&url)?;

        if resp.status_code == 401 {
            if self.has_auth() && self.try_refresh_session() {
                let retry_id = self.get_client_id()?;
                let retry_url = build_api_url(base_url, params, &retry_id)?;
                resp = self.api_get_raw(&retry_url)?;
            } else {
                self.clear_client_id();
                let refreshed_id = self.get_client_id()?;
                let retry_url = build_api_url(base_url, params, &refreshed_id)?;
                resp = self.api_get_raw(&retry_url)?;
            }
        } else if resp.status_code == 403 {
            self.clear_client_id();
            let refreshed_id = self.get_client_id()?;
            let retry_url = build_api_url(base_url, params, &refreshed_id)?;
            resp = self.api_get_raw(&retry_url)?;
        }

        if !resp.is_success() {
            return Err(MoosyncError::String(format!(
                "SoundCloud API request failed: HTTP {} for {}",
                resp.status_code, base_url
            )));
        }

        serde_json::from_slice::<T>(&resp.body).map_err(|err| {
            MoosyncError::String(format!(
                "Failed to parse SoundCloud response for {base_url}: {err}"
            ))
        })
    }

    pub fn get_me(&self) -> MoosyncResult<ScUser> {
        if !self.has_auth() {
            return Err(MoosyncError::String("Not logged in".to_string()));
        }
        let user: ScUser = self.api_get_with_retry(&format!("{API_BASE}/me"), &[])?;
        if user.id > 0 {
            *self.cached_user_id.lock().unwrap() = Some(user.id);
        }
        Ok(user)
    }

    fn require_user_id(&self) -> MoosyncResult<i64> {
        if let Some(id) = *self.cached_user_id.lock().unwrap() {
            return Ok(id);
        }
        let me = self.get_me()?;
        if me.id <= 0 {
            return Err(MoosyncError::String(
                "SoundCloud account response missing user id".to_string(),
            ));
        }
        Ok(me.id)
    }

    pub fn get_user_playlists(&self) -> MoosyncResult<Vec<ScPlaylist>> {
        if !self.has_auth() {
            return Err(MoosyncError::String("Not logged in".to_string()));
        }

        let mut playlists = Vec::new();
        let mut seen = HashSet::new();

        if let Ok(page) = self.api_get_with_retry::<ScPaginatedResponse<ScLibraryItem>>(
            &format!("{API_BASE}/me/library/all"),
            &[("limit", "50")],
        ) {
            for item in page.collection {
                if let Some(playlist) = item.playlist
                    && playlist.id > 0
                    && seen.insert(playlist.id)
                {
                    playlists.push(playlist);
                }
            }
        }

        if !playlists.is_empty() {
            return Ok(playlists);
        }

        let user_id = self.require_user_id()?;
        let page: ScPaginatedResponse<ScPlaylist> = self.api_get_with_retry(
            &format!("{API_BASE}/users/{user_id}/playlists_without_albums"),
            &[("limit", "50")],
        )?;
        for playlist in page.collection {
            if playlist.id > 0 && seen.insert(playlist.id) {
                playlists.push(playlist);
            }
        }
        Ok(playlists)
    }

    pub fn get_liked_tracks(
        &self,
        page_token: Option<&str>,
    ) -> MoosyncResult<(Vec<ScTrack>, Option<String>)> {
        if !self.has_auth() {
            return Err(MoosyncError::String("Not logged in".to_string()));
        }

        let page: ScPaginatedResponse<ScTrackLike> =
            if let Some(next_href) = page_token.filter(|t| !t.is_empty()) {
                if !next_href.starts_with(&format!("{API_BASE}/")) {
                    return Err(MoosyncError::String(
                        "Invalid SoundCloud pagination URL".to_string(),
                    ));
                }
                self.api_get_with_retry(next_href, &[])?
            } else {
                let user_id = self.require_user_id()?;
                self.api_get_with_retry(
                    &format!("{API_BASE}/users/{user_id}/track_likes"),
                    &[("limit", "50")],
                )?
            };

        let tracks = page
            .collection
            .into_iter()
            .filter_map(|like| like.track)
            .filter(|track| !is_blocked_track(track))
            .collect();
        Ok((tracks, page.next_href.filter(|h| !h.is_empty())))
    }

    pub fn search(&self, query: &str) -> MoosyncResult<SearchResults> {
        let mut client_id = self.get_client_id()?;
        let mut responses = self.exec_search_batch(query, &client_id)?;

        let all_auth_failed = responses
            .iter()
            .all(|r| r.status_code == 401 || r.status_code == 403);
        if all_auth_failed {
            if responses.iter().all(|r| r.status_code == 401)
                && self.has_auth()
                && self.try_refresh_session()
            {
                responses = self.exec_search_batch(query, &client_id)?;
            } else {
                self.clear_client_id();
                client_id = self.get_client_id()?;
                responses = self.exec_search_batch(query, &client_id)?;
            }
        }

        if responses.iter().all(|r| !r.is_success()) {
            let status = responses.first().map(|r| r.status_code).unwrap_or(0);
            return Err(MoosyncError::String(format!(
                "All SoundCloud search requests failed (status {status})"
            )));
        }

        let mut iter = responses.into_iter();
        let tracks_resp = iter.next();
        let users_resp = iter.next();
        let albums_resp = iter.next();
        let playlists_resp = iter.next();

        let tracks = parse_optional_paginated::<ScTrack>(tracks_resp, "tracks")
            .collection
            .into_iter()
            .filter(is_playable_in_search)
            .collect();
        let artists = parse_optional_paginated::<ScUser>(users_resp, "users").collection;
        let albums = parse_optional_paginated::<ScPlaylist>(albums_resp, "albums").collection;
        let playlists =
            parse_optional_paginated::<ScPlaylist>(playlists_resp, "playlists").collection;

        Ok(SearchResults {
            tracks,
            artists,
            albums,
            playlists,
        })
    }

    fn expand_short_link(&self, raw_url: &str) -> String {
        let Ok(resp) = self.api_get_raw(raw_url) else {
            return raw_url.to_string();
        };
        if let Some((_, location)) = resp
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("location"))
            && let Some(normalized) = normalize_soundcloud_url(location)
        {
            return normalized;
        }
        if let Ok(html) = resp.text() {
            for regex in [&*CANONICAL_URL_REGEX, &*OG_URL_REGEX] {
                if let Some(candidate) = regex
                    .captures(&html)
                    .and_then(|caps| caps.get(1).map(|m| m.as_str()))
                    && let Some(normalized) = normalize_soundcloud_url(candidate)
                {
                    return normalized;
                }
            }
        }
        raw_url.to_string()
    }

    pub fn resolve_url(&self, raw_url: &str) -> MoosyncResult<SearchResults> {
        let target = if is_short_link(raw_url) {
            self.expand_short_link(raw_url)
        } else {
            raw_url.to_string()
        };

        let mut client_id = self.get_client_id()?;
        let url = build_api_url(&format!("{API_BASE}/resolve"), &[("url", &target)], &client_id)?;
        let mut resp = self.api_get_raw(&url)?;

        if resp.status_code == 401 || resp.status_code == 403 {
            self.clear_client_id();
            client_id = self.get_client_id()?;
            let retry_url =
                build_api_url(&format!("{API_BASE}/resolve"), &[("url", &target)], &client_id)?;
            resp = self.api_get_raw(&retry_url)?;
        }

        if resp.status_code == 404 {
            return Ok(SearchResults {
                tracks: Vec::new(),
                artists: Vec::new(),
                albums: Vec::new(),
                playlists: Vec::new(),
            });
        }
        if !resp.is_success() {
            return Err(MoosyncError::String(format!(
                "SoundCloud resolve failed: HTTP {} for {}",
                resp.status_code, target
            )));
        }

        let value: Value = serde_json::from_slice(&resp.body).map_err(|err| {
            MoosyncError::String(format!("Failed to parse SoundCloud resolve response: {err}"))
        })?;

        let mut results = SearchResults {
            tracks: Vec::new(),
            artists: Vec::new(),
            albums: Vec::new(),
            playlists: Vec::new(),
        };
        match value["kind"].as_str() {
            Some("track") => {
                let track: ScTrack = serde_json::from_value(value).map_err(|err| {
                    MoosyncError::String(format!("Failed to parse resolved track: {err}"))
                })?;
                if !is_blocked_track(&track) {
                    results.tracks.push(track);
                }
            }
            Some("playlist") => {
                let playlist: ScPlaylist = serde_json::from_value(value).map_err(|err| {
                    MoosyncError::String(format!("Failed to parse resolved playlist: {err}"))
                })?;
                if playlist.is_album {
                    results.albums.push(playlist);
                } else {
                    results.playlists.push(playlist);
                }
            }
            Some("user") => {
                let user: ScUser = serde_json::from_value(value).map_err(|err| {
                    MoosyncError::String(format!("Failed to parse resolved user: {err}"))
                })?;
                results.artists.push(user);
            }
            _ => {}
        }
        Ok(results)
    }

    fn exec_search_batch(&self, query: &str, client_id: &str) -> MoosyncResult<Vec<HttpResponse>> {
        let headers = self.build_api_headers();
        let endpoints = [
            ("/search/tracks", "50"),
            ("/search/users", "25"),
            ("/search/albums", "25"),
            ("/search/playlists_without_albums", "25"),
        ];
        let mut requests = Vec::with_capacity(endpoints.len());
        for (path, limit) in endpoints {
            let url = append_query_params(
                &format!("{API_BASE}{path}"),
                &[
                    ("q", query),
                    ("client_id", client_id),
                    ("limit", limit),
                    ("offset", "0"),
                ],
            )
            .map_err(MoosyncError::String)?;
            requests.push(HttpRequest::get(url).headers(headers.clone()));
        }
        http::batch_request(&requests)
    }

    pub fn search_tracks(&self, query: &str, limit: usize) -> MoosyncResult<Vec<ScTrack>> {
        let limit_str = limit.to_string();
        let page: ScPaginatedResponse<ScTrack> = self.api_get_with_retry(
            &format!("{API_BASE}/search/tracks"),
            &[("q", query), ("limit", &limit_str), ("offset", "0")],
        )?;
        Ok(page
            .collection
            .into_iter()
            .filter(is_playable_in_search)
            .collect())
    }

    /// Returns `true` when `track` is playable in full (non-blocked and non-SNIP).
    fn is_usable_recommendation_track(track: &ScTrack) -> bool {
        track.id > 0
            && !track.title.trim().is_empty()
            && !is_blocked_track(track)
            && !is_snipped_track(track)
    }

    /// Fetches SoundCloud related tracks for `track_id`, excluding blocked and SNIP previews.
    pub fn get_related_tracks(&self, track_id: i64, limit: usize) -> MoosyncResult<Vec<ScTrack>> {
        let limit_str = limit.to_string();
        let page: ScPaginatedResponse<ScTrack> = self.api_get_with_retry(
            &format!("{API_BASE}/tracks/{track_id}/related"),
            &[("limit", &limit_str)],
        )?;
        Ok(page
            .collection
            .into_iter()
            .filter(Self::is_usable_recommendation_track)
            .collect())
    }

    /// Fetches trending chart tracks as a cold-start fallback, excluding blocked and SNIP tracks.
    pub fn get_charts_tracks(&self, limit: usize) -> MoosyncResult<Vec<ScTrack>> {
        let limit_str = limit.to_string();
        let page: ScPaginatedResponse<ScChartItem> = self.api_get_with_retry(
            &format!("{API_BASE}/charts"),
            &[
                ("kind", "trending"),
                ("genre", "soundcloud:genres:all-music"),
                ("limit", &limit_str),
            ],
        )?;
        Ok(page
            .collection
            .into_iter()
            .filter_map(|item| item.track)
            .filter(Self::is_usable_recommendation_track)
            .collect())
    }

    pub fn get_track(&self, track_id: i64) -> MoosyncResult<ScTrack> {
        let ids_str = track_id.to_string();
        let tracks: Vec<ScTrack> =
            self.api_get_with_retry(&format!("{API_BASE}/tracks"), &[("ids", &ids_str)])?;
        tracks
            .into_iter()
            .find(|t| t.id == track_id)
            .ok_or_else(|| MoosyncError::String(format!("SoundCloud track {track_id} not found")))
    }

    fn resolve_media_url(
        &self,
        track: &ScTrack,
        transcoding: &ScTranscoding,
    ) -> MoosyncResult<ScMediaUrlResponse> {
        let mut params = Vec::new();
        if let Some(ref auth) = track.track_authorization
            && !auth.is_empty()
        {
            params.push(("track_authorization", auth.as_str()));
        }
        let media_resp: ScMediaUrlResponse = self.api_get_with_retry(&transcoding.url, &params)?;
        if media_resp.url.is_empty() {
            return Err(MoosyncError::String(format!(
                "SoundCloud returned empty stream URL for track {}",
                track.id
            )));
        }
        Ok(media_resp)
    }

    fn fetch_manifest_text(&self, url: &str) -> MoosyncResult<String> {
        let mut headers = self.build_public_headers();
        headers.insert(
            "X-SC-Application-Id".to_string(),
            SC_APPLICATION_ID.to_string(),
        );
        let resp = http::get(url, Some(&headers))?;
        if !resp.is_success() {
            return Err(MoosyncError::String(format!(
                "Failed to fetch SoundCloud HLS manifest: HTTP {}",
                resp.status_code
            )));
        }
        resp.text()
            .map_err(|err| MoosyncError::String(format!("Invalid UTF-8 HLS manifest: {err}")))
    }

    fn resolve_ctr_drm_playback(
        &self,
        track: &ScTrack,
        transcoding: &ScTranscoding,
    ) -> MoosyncResult<ResolvedPlayback> {
        let media_resp = self.resolve_media_url(track, transcoding)?;
        let license_auth_token = media_resp
            .license_auth_token
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                MoosyncError::String(format!(
                    "SoundCloud DRM track {} missing licenseAuthToken",
                    track.id
                ))
            })?;

        let mut stream_url = media_resp.url;
        let mut manifest_text = self.fetch_manifest_text(&stream_url)?;
        if let Some(variant_url) = resolve_master_playlist_variant(&stream_url, &manifest_text) {
            manifest_text = self.fetch_manifest_text(&variant_url)?;
            stream_url = variant_url;
        }

        let pssh_uri = extract_widevine_pssh_uri(&manifest_text).ok_or_else(|| {
            MoosyncError::String(format!(
                "SoundCloud DRM manifest for track {} missing Widevine PSSH key",
                track.id
            ))
        })?;
        let pssh_box = pssh_box_from_uri(&pssh_uri).map_err(MoosyncError::String)?;
        let license_url = build_widevine_license_url(WIDEVINE_LICENSE_URL, license_auth_token)
            .map_err(MoosyncError::String)?;
        let license_headers = HashMap::from([
            ("User-Agent".to_string(), USER_AGENT.to_string()),
            (
                "Content-Type".to_string(),
                "application/octet-stream".to_string(),
            ),
            (
                "X-SC-Application-Id".to_string(),
                SC_APPLICATION_ID.to_string(),
            ),
            ("Origin".to_string(), SOUNDCLOUD_ORIGIN.to_string()),
            ("Referer".to_string(), format!("{SOUNDCLOUD_ORIGIN}/")),
        ]);

        Ok(ResolvedPlayback {
            url: stream_url,
            duration_ms: effective_duration_ms(track, false),
            widevine: Some(WidevineConfig {
                license_url,
                license_headers,
                pssh: Some(pssh_box),
                json_license: None,
                server_certificate: None,
            }),
        })
    }

    pub fn resolve_playback(&self, track_id: i64) -> MoosyncResult<ResolvedPlayback> {
        let track = self.get_track(track_id)?;
        self.resolve_track_playback(&track)
    }

    pub fn resolve_track_playback(&self, track: &ScTrack) -> MoosyncResult<ResolvedPlayback> {
        let track_id = track.id;
        if is_blocked_track(track) {
            return Err(MoosyncError::String(format!(
                "SoundCloud track {track_id} is geo-blocked or unavailable"
            )));
        }
        if is_snipped_track(track) {
            return Err(MoosyncError::String(format!(
                "SoundCloud Go+ preview track (SNIP) {track_id} cannot be streamed in full"
            )));
        }
        let candidates = ranked_playable_transcodings(track);
        let best = candidates.first().copied().ok_or_else(|| {
            MoosyncError::String(format!(
                "SoundCloud track {track_id} has no playable stream"
            ))
        })?;

        if !is_ctr_drm_transcoding(best) {
            let media_resp = self.resolve_media_url(track, best)?;
            return Ok(ResolvedPlayback {
                url: media_resp.url,
                duration_ms: effective_duration_ms(track, false),
                widevine: None,
            });
        }

        match self.resolve_ctr_drm_playback(track, best) {
            Ok(resolved) => Ok(resolved),
            Err(drm_err) => {
                if let Some(fallback) = select_unencrypted_transcoding(track) {
                    warn!(
                        "SoundCloud DRM resolution failed for track {track_id} ({drm_err:?}); falling back to unencrypted stream"
                    );
                    let media_resp = self.resolve_media_url(track, fallback)?;
                    return Ok(ResolvedPlayback {
                        url: media_resp.url,
                        duration_ms: effective_duration_ms(track, false),
                        widevine: None,
                    });
                }
                Err(drm_err)
            }
        }
    }

    pub fn get_playlist_tracks(&self, playlist_id: i64) -> MoosyncResult<Vec<ScTrack>> {
        let playlist: ScPlaylist =
            self.api_get_with_retry(&format!("{API_BASE}/playlists/{playlist_id}"), &[])?;

        let ordered_ids: Vec<i64> = playlist.tracks.iter().map(|t| t.id).collect();
        let mut hydrated: HashMap<i64, ScTrack> = HashMap::new();
        let mut missing_ids = Vec::new();

        for stub in playlist.tracks {
            let id = stub.id;
            if let Some(full) = stub.into_full_track() {
                hydrated.insert(id, full);
            } else {
                missing_ids.push(id);
            }
        }

        if !missing_ids.is_empty() {
            let client_id = self.get_client_id()?;
            let headers = self.build_api_headers();
            let mut requests = Vec::new();
            for chunk in missing_ids.chunks(50) {
                let ids_param = chunk
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                let url = append_query_params(
                    &format!("{API_BASE}/tracks"),
                    &[("ids", &ids_param), ("client_id", &client_id)],
                )
                .map_err(MoosyncError::String)?;
                requests.push(HttpRequest::get(url).headers(headers.clone()));
            }
            let responses = http::batch_request(&requests)?;
            for resp in responses {
                if !resp.is_success() {
                    warn!(
                        "Failed to hydrate SoundCloud track batch: HTTP {}",
                        resp.status_code
                    );
                    continue;
                }
                match serde_json::from_slice::<Vec<ScTrack>>(&resp.body) {
                    Ok(batch) => {
                        for track in batch {
                            hydrated.insert(track.id, track);
                        }
                    }
                    Err(err) => {
                        warn!("Failed to parse hydrated SoundCloud track batch: {err}");
                    }
                }
            }
        }

        let ordered_tracks = ordered_ids
            .into_iter()
            .filter_map(|id| hydrated.remove(&id))
            .filter(|track| !is_blocked_track(track))
            .collect();
        Ok(ordered_tracks)
    }

    pub fn get_artist_tracks(
        &self,
        user_id: i64,
        page_token: Option<&str>,
    ) -> MoosyncResult<(Vec<ScTrack>, Option<String>)> {
        let page: ScPaginatedResponse<ScTrack> =
            if let Some(next_href) = page_token.filter(|t| !t.is_empty()) {
                if !next_href.starts_with(&format!("{API_BASE}/")) {
                    return Err(MoosyncError::String(
                        "Invalid SoundCloud pagination URL".to_string(),
                    ));
                }
                self.api_get_with_retry(next_href, &[])?
            } else {
                let tracks_page: ScPaginatedResponse<ScTrack> = self.api_get_with_retry(
                    &format!("{API_BASE}/users/{user_id}/tracks"),
                    &[("limit", "50")],
                )?;
                if tracks_page.collection.is_empty() {
                    self.api_get_with_retry(
                        &format!("{API_BASE}/users/{user_id}/toptracks"),
                        &[("limit", "50")],
                    )?
                } else {
                    tracks_page
                }
            };

        let tracks = page
            .collection
            .into_iter()
            .filter(|track| !is_blocked_track(track))
            .collect();
        Ok((tracks, page.next_href.filter(|h| !h.is_empty())))
    }
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn persist_secure_string(key: &str, value: Option<&str>) {
    let res = match value {
        Some(v) => api::set_secure(key, &v),
        None => api::delete_secure(key),
    };
    if let Err(err) = res {
        warn!("Failed to persist secure SoundCloud key '{key}': {err:?}");
    }
}

fn build_api_url(
    base_url: &str,
    params: &[(&str, &str)],
    client_id: &str,
) -> MoosyncResult<String> {
    let mut all_params: Vec<(&str, &str)> = params.to_vec();
    if !base_url.contains("client_id=") && !all_params.iter().any(|(k, _)| *k == "client_id") {
        all_params.push(("client_id", client_id));
    }
    append_query_params(base_url, &all_params).map_err(MoosyncError::String)
}

fn parse_optional_paginated<T: DeserializeOwned + Default>(
    resp: Option<HttpResponse>,
    label: &str,
) -> ScPaginatedResponse<T> {
    let Some(r) = resp else {
        return ScPaginatedResponse {
            collection: Vec::new(),
            next_href: None,
        };
    };
    if !r.is_success() {
        warn!(
            "SoundCloud {label} search returned HTTP {}",
            r.status_code
        );
        return ScPaginatedResponse {
            collection: Vec::new(),
            next_href: None,
        };
    }
    match serde_json::from_slice::<ScPaginatedResponse<T>>(&r.body) {
        Ok(parsed) => parsed,
        Err(err) => {
            warn!("Failed to parse SoundCloud {label} search response: {err}");
            ScPaginatedResponse {
                collection: Vec::new(),
                next_href: None,
            }
        }
    }
}
