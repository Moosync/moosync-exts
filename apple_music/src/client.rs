use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult, error, info,
    types::{Album, Artist, Playlist, SearchResult, Song},
    warn,
};
use ramdl::stream_info::StreamInfo;
use ramdl::{AMP_API_URL, AppleMusicDownloader};
use serde_json::Value as JsonValue;
use url::Url;

use crate::matching::{CatalogTrackCandidate, EXTENSION_PACKAGE_NAME};
use crate::pagination::{
    ARTIST_SONGS_PAGE_LIMIT, PLAYLISTS_PAGE_LIMIT, TRACKS_PAGE_LIMIT, extract_next_page_token,
    resolve_page_path,
};
use crate::url_parser::AppleMusicUrl;
use crate::utils::{
    album_from_search, artist_from_search, candidate_from_search_json, catalog_song_from_json,
    format_artwork_url, library_playlist_from_json, library_song_from_json, playlist_from_search,
    resolve_m3u8_stream, song_from_ramdl, song_from_search,
};

const MUSIC_USER_TOKEN_HEADER: &str = "Music-User-Token";
const DEFAULT_USERNAME: &str = "Apple Music User";
const MAX_ME_PAGES: usize = 100;

pub struct AppleMusicClient {
    downloader: Mutex<AppleMusicDownloader>,
}

impl AppleMusicClient {
    pub fn new(media_user_token: Option<String>) -> Self {
        let token = media_user_token.unwrap_or_default();
        let downloader = match block_on(AppleMusicDownloader::new_with_media_user_token(&token)) {
            Ok(dl) => dl,
            Err(e) => {
                error!("Failed to initialize Apple Music downloader: {:?}", e);
                AppleMusicDownloader::default()
            }
        };
        Self {
            downloader: Mutex::new(downloader),
        }
    }

    pub fn has_user_token(&self) -> bool {
        !self
            .downloader
            .lock()
            .unwrap()
            .media_user_token()
            .trim()
            .is_empty()
    }

    pub fn set_user_token(&self, token: &str) -> MoosyncResult<()> {
        let mut downloader = self.downloader.lock().unwrap();
        *downloader = block_on(AppleMusicDownloader::new_with_media_user_token(token))
            .map_err(|e| format!("Failed to re-initialize with token: {:?}", e))?;
        Ok(())
    }

    fn get_me_json(downloader: &AppleMusicDownloader, path: &str) -> MoosyncResult<JsonValue> {
        let token = downloader.media_user_token();
        if token.is_empty() {
            return Err("Not logged in".into());
        }
        let url = format!("{AMP_API_URL}{path}");
        let resp = block_on(
            downloader
                .client()
                .get(&url)
                .header(MUSIC_USER_TOKEN_HEADER, token)
                .send(),
        )
        .map_err(|e| format!("Apple Music request to {path} failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let body = block_on(resp.text()).unwrap_or_default();
            return Err(format!("Apple Music {path} returned {status}: {body}").into());
        }
        block_on(resp.json::<JsonValue>())
            .map_err(|e| format!("Failed to parse JSON from {path}: {e}").into())
    }

    pub fn get_username(&self) -> Option<String> {
        let downloader = self.downloader.lock().unwrap();
        if downloader.media_user_token().is_empty() {
            return None;
        }
        match Self::get_me_json(&downloader, "/v1/me/social-profile") {
            Ok(json) => {
                let name = json["data"][0]["attributes"]["name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                Some(name.unwrap_or_else(|| DEFAULT_USERNAME.to_string()))
            }
            Err(e) => {
                warn!("Failed to fetch Apple Music social profile: {:?}", e);
                Some(DEFAULT_USERNAME.to_string())
            }
        }
    }

    fn get_amp_page(
        downloader: &AppleMusicDownloader,
        path: &str,
        require_user_token: bool,
        allow_not_found_empty: bool,
        default_limit: usize,
    ) -> MoosyncResult<(Vec<JsonValue>, Option<String>)> {
        let url = format!("{AMP_API_URL}{path}");
        let mut request = downloader.client().get(&url);
        if require_user_token {
            let token = downloader.media_user_token();
            if token.trim().is_empty() {
                return Err("Not logged in".into());
            }
            request = request.header(MUSIC_USER_TOKEN_HEADER, token);
        }

        let resp = block_on(request.send())
            .map_err(|e| format!("Apple Music request to {path} failed: {e}"))?;
        let status = resp.status();
        if allow_not_found_empty && status == reqwest::StatusCode::NOT_FOUND {
            return Ok((Vec::new(), None));
        }
        if !status.is_success() {
            let body = block_on(resp.text()).unwrap_or_default();
            return Err(format!("Apple Music {path} returned {status}: {body}").into());
        }
        let json = block_on(resp.json::<JsonValue>())
            .map_err(|e| format!("Failed to parse JSON from {path}: {e}"))?;
        let items = json["data"].as_array().cloned().unwrap_or_default();
        let next = extract_next_page_token(
            json["next"].as_str(),
            path,
            items.is_empty(),
            default_limit,
        );
        Ok((items, next))
    }

    fn get_me_paginated_items(
        downloader: &AppleMusicDownloader,
        initial_path: &str,
        default_limit: usize,
    ) -> MoosyncResult<Vec<JsonValue>> {
        if downloader.media_user_token().trim().is_empty() {
            return Err("Not logged in".into());
        }

        let mut items = Vec::new();
        let mut visited = HashSet::new();
        let mut next_path = Some(resolve_page_path(initial_path, None, default_limit)?);
        let mut page = 0usize;

        while let Some(path) = next_path.take() {
            if page >= MAX_ME_PAGES || !visited.insert(path.clone()) {
                break;
            }
            let (page_items, next) =
                Self::get_amp_page(downloader, &path, true, page == 0, default_limit)?;
            items.extend(page_items);
            next_path = next;
            page += 1;
        }

        Ok(items)
    }

    pub fn get_playlists(&self) -> MoosyncResult<Vec<Playlist>> {
        let downloader = self.downloader.lock().unwrap();
        let items = Self::get_me_paginated_items(
            &downloader,
            "/v1/me/library/playlists?limit=100",
            PLAYLISTS_PAGE_LIMIT,
        )?;
        let playlists = items.iter().filter_map(library_playlist_from_json).collect();
        Ok(playlists)
    }

    pub fn search_catalog_songs(
        &self,
        query: &str,
        limit: usize,
    ) -> MoosyncResult<Vec<CatalogTrackCandidate>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err("Search query cannot be empty".into());
        }

        let downloader = self.downloader.lock().unwrap();
        let endpoint = format!("{AMP_API_URL}/v1/catalog/{}/search", downloader.store_front());
        let limit_str = limit.to_string();
        let url = Url::parse_with_params(
            &endpoint,
            &[("term", trimmed), ("types", "songs"), ("limit", &limit_str)],
        )
        .map_err(|e| format!("Failed to build Apple Music search URL: {e}"))?;

        let resp = block_on(downloader.client().get(url.as_str()).send())
            .map_err(|e| format!("Apple Music catalog search failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let body = block_on(resp.text()).unwrap_or_default();
            return Err(format!("Apple Music search returned {status}: {body}").into());
        }
        let json = block_on(resp.json::<JsonValue>())
            .map_err(|e| format!("Failed to parse Apple Music search response: {e}"))?;
        let candidates = json["results"]["songs"]["data"]
            .as_array()
            .map(|items| items.iter().filter_map(candidate_from_search_json).collect())
            .unwrap_or_default();
        Ok(candidates)
    }

    pub fn search(&self, query: String) -> MoosyncResult<SearchResult> {
        let downloader = self.downloader.lock().unwrap();
        let res =
            block_on(downloader.search(&query)).map_err(|e| format!("Search failed: {:?}", e))?;

        let songs: Vec<Song> = res.songs.iter().map(song_from_search).collect();
        let albums: Vec<Album> = res.albums.iter().map(album_from_search).collect();
        let artists: Vec<Artist> = res.artists.iter().map(artist_from_search).collect();
        let playlists: Vec<Playlist> = res.playlists.iter().map(playlist_from_search).collect();

        Ok(SearchResult {
            songs,
            albums,
            artists,
            playlists,
            genres: vec![],
        })
    }

    pub fn get_song(&self, id: &str) -> MoosyncResult<Option<Song>> {
        let downloader = self.downloader.lock().unwrap();
        match block_on(downloader.get_songs(id)) {
            Ok(song) => Ok(Some(song_from_ramdl(&song))),
            Err(e) => {
                warn!("Failed to fetch song {}: {:?}", id, e);
                Ok(None)
            }
        }
    }

    pub fn get_album(&self, id: &str) -> MoosyncResult<Option<Album>> {
        let downloader = self.downloader.lock().unwrap();
        let store_front = downloader.store_front();
        let url = format!("{AMP_API_URL}/v1/catalog/{store_front}/albums/{id}");
        let res = match block_on(downloader.client().get(&url).send()) {
            Ok(resp) => resp,
            Err(e) => {
                warn!("Failed to fetch album {}: {:?}", id, e);
                return Ok(None);
            }
        };
        if !res.status().is_success() {
            warn!("Apple Music album lookup {} returned {}", id, res.status());
            return Ok(None);
        }
        let body: JsonValue = match block_on(res.json()) {
            Ok(v) => v,
            Err(e) => {
                warn!("Failed to parse album {} response: {:?}", id, e);
                return Ok(None);
            }
        };
        let Some(item) = body["data"].get(0) else {
            return Ok(None);
        };
        let album_id = item["id"].as_str().unwrap_or(id);
        let attrs = &item["attributes"];
        let Some(name) = attrs["name"].as_str().map(ToString::to_string) else {
            return Ok(None);
        };
        let cover = attrs["artwork"]["url"]
            .as_str()
            .map(|tpl| format_artwork_url(tpl, 600));
        Ok(Some(Album {
            album_id: Some(format!("applemusic:album:{album_id}")),
            album_name: Some(name),
            album_artist: attrs["artistName"].as_str().map(ToString::to_string),
            album_coverpath_high: cover,
            album_song_count: attrs["trackCount"].as_f64().unwrap_or(0.0),
            year: attrs["releaseDate"].as_str().map(ToString::to_string),
            extension: Some(EXTENSION_PACKAGE_NAME.into()),
            ..Default::default()
        }))
    }

    pub fn get_playlist(&self, id: &str) -> MoosyncResult<Option<Playlist>> {
        let downloader = self.downloader.lock().unwrap();
        let (url, needs_auth) = if id.starts_with("p.") {
            (format!("{AMP_API_URL}/v1/me/library/playlists/{id}"), true)
        } else {
            (
                format!(
                    "{AMP_API_URL}/v1/catalog/{}/playlists/{id}",
                    downloader.store_front()
                ),
                false,
            )
        };
        let mut request = downloader.client().get(&url);
        if needs_auth {
            let token = downloader.media_user_token();
            if token.trim().is_empty() {
                warn!("Cannot fetch library playlist {id}: not logged in");
                return Ok(None);
            }
            request = request.header(MUSIC_USER_TOKEN_HEADER, token);
        }
        let res = match block_on(request.send()) {
            Ok(resp) => resp,
            Err(e) => {
                warn!("Failed to fetch playlist {}: {:?}", id, e);
                return Ok(None);
            }
        };
        if !res.status().is_success() {
            warn!(
                "Apple Music playlist lookup {} returned {}",
                id,
                res.status()
            );
            return Ok(None);
        }
        let body: JsonValue = match block_on(res.json()) {
            Ok(v) => v,
            Err(e) => {
                warn!("Failed to parse playlist {} response: {:?}", id, e);
                return Ok(None);
            }
        };
        Ok(body["data"].get(0).and_then(library_playlist_from_json))
    }

    pub fn get_artist(&self, id: &str) -> MoosyncResult<Option<Artist>> {
        let downloader = self.downloader.lock().unwrap();
        let store_front = downloader.store_front();
        let url = format!("{AMP_API_URL}/v1/catalog/{store_front}/artists/{id}");
        let res = match block_on(downloader.client().get(&url).send()) {
            Ok(resp) => resp,
            Err(e) => {
                warn!("Failed to fetch artist {}: {:?}", id, e);
                return Ok(None);
            }
        };
        if !res.status().is_success() {
            warn!("Apple Music artist lookup {} returned {}", id, res.status());
            return Ok(None);
        }
        let body: JsonValue = match block_on(res.json()) {
            Ok(v) => v,
            Err(e) => {
                warn!("Failed to parse artist {} response: {:?}", id, e);
                return Ok(None);
            }
        };
        let Some(item) = body["data"].get(0) else {
            return Ok(None);
        };
        let artist_id = item["id"].as_str().unwrap_or(id);
        let name = item["attributes"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if name.is_empty() {
            return Ok(None);
        }
        let cover = item["attributes"]["artwork"]["url"]
            .as_str()
            .map(|tpl| format_artwork_url(tpl, 600));
        Ok(Some(Artist {
            artist_id: Some(format!("applemusic:artist:{artist_id}")),
            artist_name: Some(name),
            artist_coverpath: cover,
            extension: Some(EXTENSION_PACKAGE_NAME.into()),
            ..Default::default()
        }))
    }

    pub fn resolve_url(&self, target: AppleMusicUrl) -> MoosyncResult<SearchResult> {
        let mut res = SearchResult::default();
        match target {
            AppleMusicUrl::Song(id) => {
                if let Some(song) = self.get_song(&id)? {
                    res.songs.push(song);
                }
            }
            AppleMusicUrl::Album(id) => {
                if let Some(album) = self.get_album(&id)? {
                    res.albums.push(album);
                }
            }
            AppleMusicUrl::Playlist(id) => {
                if let Some(playlist) = self.get_playlist(&id)? {
                    res.playlists.push(playlist);
                }
            }
            AppleMusicUrl::Artist(id) => {
                if let Some(artist) = self.get_artist(&id)? {
                    res.artists.push(artist);
                }
            }
        }
        Ok(res)
    }

    pub fn get_album_songs(
        &self,
        id: &str,
        page_token: Option<&str>,
    ) -> MoosyncResult<(Vec<Song>, Option<String>)> {
        let downloader = self.downloader.lock().unwrap();
        let initial_path = format!(
            "/v1/catalog/{}/albums/{id}/tracks?limit={TRACKS_PAGE_LIMIT}",
            downloader.store_front()
        );
        let path = resolve_page_path(&initial_path, page_token, TRACKS_PAGE_LIMIT)?;
        let (items, next) =
            Self::get_amp_page(&downloader, &path, false, false, TRACKS_PAGE_LIMIT)?;
        let songs = items.iter().filter_map(catalog_song_from_json).collect();
        Ok((songs, next))
    }

    pub fn get_playlist_songs(
        &self,
        id: &str,
        page_token: Option<&str>,
    ) -> MoosyncResult<(Vec<Song>, Option<String>)> {
        let downloader = self.downloader.lock().unwrap();
        if id.starts_with("p.") {
            let initial_path =
                format!("/v1/me/library/playlists/{id}/tracks?limit={TRACKS_PAGE_LIMIT}");
            let path = resolve_page_path(&initial_path, page_token, TRACKS_PAGE_LIMIT)?;
            let (items, next) = Self::get_amp_page(
                &downloader,
                &path,
                true,
                page_token.is_none(),
                TRACKS_PAGE_LIMIT,
            )?;
            let songs = items.iter().filter_map(library_song_from_json).collect();
            return Ok((songs, next));
        }

        let initial_path = format!(
            "/v1/catalog/{}/playlists/{id}/tracks?limit={TRACKS_PAGE_LIMIT}",
            downloader.store_front()
        );
        let path = resolve_page_path(&initial_path, page_token, TRACKS_PAGE_LIMIT)?;
        let (items, next) =
            Self::get_amp_page(&downloader, &path, false, false, TRACKS_PAGE_LIMIT)?;
        let songs = items.iter().filter_map(catalog_song_from_json).collect();
        Ok((songs, next))
    }

    pub fn get_artist_songs(
        &self,
        id: &str,
        page_token: Option<&str>,
    ) -> MoosyncResult<(Vec<Song>, Option<String>)> {
        let downloader = self.downloader.lock().unwrap();
        let initial_path = format!(
            "/v1/catalog/{}/artists/{id}/view/top-songs?limit={ARTIST_SONGS_PAGE_LIMIT}",
            downloader.store_front()
        );
        let path = resolve_page_path(&initial_path, page_token, ARTIST_SONGS_PAGE_LIMIT)?;
        let (items, next) =
            Self::get_amp_page(&downloader, &path, false, false, ARTIST_SONGS_PAGE_LIMIT)?;
        let songs = items.iter().filter_map(catalog_song_from_json).collect();
        Ok((songs, next))
    }

    pub fn get_recommendations(&self) -> MoosyncResult<Vec<Song>> {
        let downloader = self.downloader.lock().unwrap();
        let songs = block_on(downloader.get_charts())
            .map_err(|e| format!("Failed to fetch recommendations: {:?}", e))?;
        Ok(songs.iter().map(song_from_ramdl).collect())
    }

    pub fn get_playback_details(
        &self,
        song_id: &str,
    ) -> MoosyncResult<(String, Option<String>, Option<Duration>)> {
        let downloader = self.downloader.lock().unwrap();
        if downloader.media_user_token().trim().is_empty() {
            return Err("Webplayback resolution failed: not logged in".into());
        }
        info!("Resolving playback details for song: {}", song_id);

        let webplayback = block_on(downloader.get_webplayback(song_id))
            .map_err(|e| format!("Webplayback resolution failed for {}: {:?}", song_id, e))?;
        let asset = webplayback
            .song_list
            .first()
            .and_then(|s| {
                s.assets
                    .iter()
                    .find(|t| t.flavor == "28:ctrp256")
                    .or_else(|| s.assets.iter().find(|t| t.flavor == "32:ctrp64"))
            })
            .ok_or_else(|| {
                format!(
                    "No playable webplayback asset available for song {}",
                    song_id
                )
            })?;

        let duration = Some(Duration::from_millis(asset.metadata.duration));
        let m3u8_res = block_on(downloader.client().get(&asset.url).send())
            .ok()
            .and_then(|resp| block_on(resp.bytes()).ok())
            .and_then(|bytes| resolve_m3u8_stream(&asset.url, &bytes));

        let (stream_url, drm_key) = if let Some((resolved_url, pssh)) = m3u8_res {
            let stream_info = StreamInfo {
                stream_url: resolved_url.clone(),
                pssh,
                codec: String::new(),
            };
            let key = match block_on(downloader.get_decryption_key(&stream_info, song_id)) {
                Ok(k) => {
                    info!("Successfully acquired Widevine DRM decryption key");
                    Some(k)
                }
                Err(e) => {
                    warn!("Failed to acquire DRM key: {:?}", e);
                    None
                }
            };
            (resolved_url, key)
        } else {
            (asset.url.clone(), None)
        };

        Ok((stream_url, drm_key, duration))
    }
}
