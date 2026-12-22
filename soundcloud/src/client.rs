use std::collections::HashMap;
use std::sync::Mutex;

use moosync_edk::{
    MoosyncError, MoosyncResult,
    http::{self, HttpRequest, HttpResponse},
    warn,
};
use serde::de::DeserializeOwned;

use crate::models::{
    API_BASE, SOUNDCLOUD_HOME, ScMediaUrlResponse, ScPaginatedResponse, ScPlaylist, ScTrack,
    ScUser, append_query_params, effective_duration_ms, extract_asset_urls, extract_client_id,
    is_blocked_track, is_playable_in_search, is_snipped_track, select_playable_transcoding,
};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub struct SearchResults {
    pub tracks: Vec<ScTrack>,
    pub artists: Vec<ScUser>,
    pub albums: Vec<ScPlaylist>,
    pub playlists: Vec<ScPlaylist>,
}

pub struct SoundcloudClient {
    client_id: Mutex<Option<String>>,
}

impl SoundcloudClient {
    pub fn new() -> Self {
        Self {
            client_id: Mutex::new(None),
        }
    }

    fn build_headers(&self) -> HashMap<String, String> {
        let mut headers = HashMap::new();
        headers.insert("User-Agent".to_string(), USER_AGENT.to_string());
        headers
    }

    fn clear_client_id(&self) {
        *self.client_id.lock().unwrap() = None;
    }

    pub fn get_client_id(&self) -> MoosyncResult<String> {
        if let Some(ref cached) = *self.client_id.lock().unwrap() {
            return Ok(cached.clone());
        }

        let headers = HashMap::from([("User-Agent".to_string(), USER_AGENT.to_string())]);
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
        let headers = self.build_headers();
        http::get(url, Some(&headers))
    }

    fn api_get_with_retry<T: DeserializeOwned>(
        &self,
        base_url: &str,
        params: &[(&str, &str)],
    ) -> MoosyncResult<T> {
        let client_id = self.get_client_id()?;
        let url = build_api_url(base_url, params, &client_id)?;
        let mut resp = self.api_get_raw(&url)?;

        if resp.status_code == 401 || resp.status_code == 403 {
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

    pub fn search(&self, query: &str) -> MoosyncResult<SearchResults> {
        let mut client_id = self.get_client_id()?;
        let mut responses = self.exec_search_batch(query, &client_id)?;

        let all_auth_failed = responses
            .iter()
            .all(|r| r.status_code == 401 || r.status_code == 403);
        if all_auth_failed {
            self.clear_client_id();
            client_id = self.get_client_id()?;
            responses = self.exec_search_batch(query, &client_id)?;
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

    fn exec_search_batch(&self, query: &str, client_id: &str) -> MoosyncResult<Vec<HttpResponse>> {
        let headers = self.build_headers();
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

    pub fn get_track(&self, track_id: i64) -> MoosyncResult<ScTrack> {
        let ids_str = track_id.to_string();
        let tracks: Vec<ScTrack> =
            self.api_get_with_retry(&format!("{API_BASE}/tracks"), &[("ids", &ids_str)])?;
        tracks
            .into_iter()
            .find(|t| t.id == track_id)
            .ok_or_else(|| MoosyncError::String(format!("SoundCloud track {track_id} not found")))
    }

    pub fn resolve_playback(&self, track_id: i64) -> MoosyncResult<(String, u64)> {
        let track = self.get_track(track_id)?;
        if is_blocked_track(&track) {
            return Err(MoosyncError::String(format!(
                "SoundCloud track {track_id} is geo-blocked or unavailable"
            )));
        }
        if is_snipped_track(&track) {
            return Err(MoosyncError::String(format!(
                "SoundCloud Go+ preview track (SNIP) {track_id} cannot be streamed in full"
            )));
        }
        let transcoding = select_playable_transcoding(&track).ok_or_else(|| {
            MoosyncError::String(format!(
                "SoundCloud track {track_id} has no unencrypted playable stream"
            ))
        })?;

        let mut params = Vec::new();
        if let Some(ref auth) = track.track_authorization
            && !auth.is_empty()
        {
            params.push(("track_authorization", auth.as_str()));
        }

        let media_resp: ScMediaUrlResponse = self.api_get_with_retry(&transcoding.url, &params)?;
        if media_resp.url.is_empty() {
            return Err(MoosyncError::String(format!(
                "SoundCloud returned empty stream URL for track {track_id}"
            )));
        }
        Ok((media_resp.url, effective_duration_ms(&track, false)))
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
            let headers = self.build_headers();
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
