use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult, error, info,
    types::{
        Album, Artist, Playlist, SearchResult, Song, WidevineConfig, WidevineJsonLicense,
    },
    warn,
};
use ramdl::{AMP_API_URL, AppleMusicDownloader, LICENSE_API_URL};
use serde_json::{Value as JsonValue, json};
use url::Url;

use crate::matching::{CatalogTrackCandidate, EXTENSION_PACKAGE_NAME};
use crate::pagination::{
    ARTIST_SONGS_PAGE_LIMIT, PLAYLISTS_PAGE_LIMIT, TRACKS_PAGE_LIMIT, extract_next_page_token,
    resolve_page_path,
};
use crate::pssh::wrap_pssh_box_from_uri;
use crate::recommendations::{
    PersonalRecResourceRef, extract_artist_ids_from_data, extract_personal_recommendation_refs,
    extract_song_artist_ids, interleave_groups, is_catalog_digits,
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

    /// Returns the active Apple Music catalog storefront code (e.g., `"us"`).
    pub fn storefront(&self) -> String {
        let sf = self
            .downloader
            .lock()
            .unwrap()
            .store_front()
            .trim()
            .to_ascii_lowercase();
        if sf.is_empty() { "us".to_string() } else { sf }
    }

    pub fn set_user_token(&self, token: &str) -> MoosyncResult<()> {
        let mut downloader = self.downloader.lock().unwrap();
        let updated = block_on(AppleMusicDownloader::new_with_media_user_token(token))
            .map_err(|e| format!("Failed to re-initialize with token: {:?}", e))?;
        *downloader = updated;
        Ok(())
    }

    fn fetch_amp_json(
        downloader: &AppleMusicDownloader,
        url: &str,
        require_user_token: bool,
        allow_not_found_none: bool,
        label: &str,
    ) -> MoosyncResult<Option<JsonValue>> {
        let mut request = downloader.client().get(url);
        if require_user_token {
            let token = downloader.media_user_token();
            if token.trim().is_empty() {
                return Err("Not logged in".into());
            }
            request = request.header(MUSIC_USER_TOKEN_HEADER, token);
        }
        let resp = block_on(request.send())
            .map_err(|e| format!("Apple Music request to {label} failed: {e}"))?;
        let status = resp.status();
        if allow_not_found_none && status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            let body = block_on(resp.text()).unwrap_or_default();
            return Err(format!("Apple Music {label} returned {status}: {body}").into());
        }
        let json = block_on(resp.json::<JsonValue>())
            .map_err(|e| format!("Failed to parse JSON from {label}: {e}"))?;
        Ok(Some(json))
    }

    fn get_me_json(downloader: &AppleMusicDownloader, path: &str) -> MoosyncResult<JsonValue> {
        let url = format!("{AMP_API_URL}{path}");
        Self::fetch_amp_json(downloader, &url, true, false, path)?
            .ok_or_else(|| format!("Empty response from {path}").into())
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
        let Some(json) = Self::fetch_amp_json(
            downloader,
            &url,
            require_user_token,
            allow_not_found_empty,
            path,
        )?
        else {
            return Ok((Vec::new(), None));
        };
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

        let Some(json) = Self::fetch_amp_json(&downloader, url.as_str(), false, false, "search")?
        else {
            return Ok(Vec::new());
        };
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
        let url = format!(
            "{AMP_API_URL}/v1/catalog/{}/albums/{id}",
            downloader.store_front()
        );
        let body = match Self::fetch_amp_json(&downloader, &url, false, false, &format!("album {id}"))
        {
            Ok(Some(v)) => v,
            Ok(None) => return Ok(None),
            Err(e) => {
                warn!("Failed to fetch album {id}: {e}");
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
        let body = match Self::fetch_amp_json(
            &downloader,
            &url,
            needs_auth,
            false,
            &format!("playlist {id}"),
        ) {
            Ok(Some(v)) => v,
            Ok(None) => return Ok(None),
            Err(e) => {
                warn!("Failed to fetch playlist {id}: {e}");
                return Ok(None);
            }
        };
        Ok(body["data"].get(0).and_then(library_playlist_from_json))
    }

    pub fn get_artist(&self, id: &str) -> MoosyncResult<Option<Artist>> {
        let downloader = self.downloader.lock().unwrap();
        let url = format!(
            "{AMP_API_URL}/v1/catalog/{}/artists/{id}",
            downloader.store_front()
        );
        let body = match Self::fetch_amp_json(&downloader, &url, false, false, &format!("artist {id}"))
        {
            Ok(Some(v)) => v,
            Ok(None) => return Ok(None),
            Err(e) => {
                warn!("Failed to fetch artist {id}: {e}");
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
        if id.starts_with("l.") {
            let initial_path =
                format!("/v1/me/library/albums/{id}/tracks?limit={TRACKS_PAGE_LIMIT}");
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

    /// Fetches catalog artist IDs associated with an Apple Music catalog `song_id`.
    pub fn get_song_artist_ids(&self, song_id: &str) -> MoosyncResult<Vec<String>> {
        let downloader = self.downloader.lock().unwrap();
        let url = format!(
            "{AMP_API_URL}/v1/catalog/{}/songs/{song_id}?include=artists",
            downloader.store_front()
        );
        let Some(json) = Self::fetch_amp_json(
            &downloader,
            &url,
            false,
            true,
            &format!("song artists {song_id}"),
        )?
        else {
            return Ok(Vec::new());
        };
        Ok(extract_song_artist_ids(&json))
    }

    /// Searches Apple Music catalog artists for `term`, preferring an exact name match.
    pub fn search_catalog_artist_id(
        &self,
        term: &str,
        expected_artist: Option<&str>,
    ) -> MoosyncResult<Option<String>> {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let downloader = self.downloader.lock().unwrap();
        let endpoint = format!("{AMP_API_URL}/v1/catalog/{}/search", downloader.store_front());
        let url = Url::parse_with_params(
            &endpoint,
            &[("term", trimmed), ("types", "artists"), ("limit", "5")],
        )
        .map_err(|e| format!("Failed to build Apple Music artist search URL: {e}"))?;
        let Some(json) =
            Self::fetch_amp_json(&downloader, url.as_str(), false, true, "artist search")?
        else {
            return Ok(None);
        };
        let Some(items) = json
            .pointer("/results/artists/data")
            .and_then(JsonValue::as_array)
        else {
            return Ok(None);
        };
        if let Some(target) = expected_artist.map(str::trim).filter(|s| !s.is_empty()) {
            let target_lower = target.to_lowercase();
            if let Some(matched) = items.iter().find(|item| {
                item.pointer("/attributes/name")
                    .and_then(JsonValue::as_str)
                    .is_some_and(|name| name.trim().to_lowercase() == target_lower)
            }) && let Some(id) = matched
                .get("id")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|id| is_catalog_digits(id))
            {
                return Ok(Some(id.to_string()));
            }
        }
        Ok(items
            .iter()
            .filter_map(|item| item.get("id").and_then(JsonValue::as_str).map(str::trim))
            .find(|id| is_catalog_digits(id))
            .map(ToString::to_string))
    }

    /// Fetches up to `limit` similar catalog artist IDs for `artist_id`.
    pub fn get_similar_artist_ids(
        &self,
        artist_id: &str,
        limit: usize,
    ) -> MoosyncResult<Vec<String>> {
        let downloader = self.downloader.lock().unwrap();
        let url = format!(
            "{AMP_API_URL}/v1/catalog/{}/artists/{artist_id}/view/similar-artists?limit={limit}",
            downloader.store_front()
        );
        let Some(json) = Self::fetch_amp_json(
            &downloader,
            &url,
            false,
            true,
            &format!("similar artists {artist_id}"),
        )?
        else {
            return Ok(Vec::new());
        };
        Ok(extract_artist_ids_from_data(&json, limit))
    }

    /// Fetches up to `limit` top catalog songs for `artist_id`.
    pub fn get_artist_top_songs_limited(
        &self,
        artist_id: &str,
        limit: usize,
    ) -> MoosyncResult<Vec<Song>> {
        let downloader = self.downloader.lock().unwrap();
        let path = format!(
            "/v1/catalog/{}/artists/{artist_id}/view/top-songs?limit={limit}",
            downloader.store_front()
        );
        let (items, _) = Self::get_amp_page(&downloader, &path, false, true, limit)?;
        Ok(items.iter().filter_map(catalog_song_from_json).collect())
    }

    /// Fetches a personal Apple Music endpoint and extracts embedded songs plus bounded refs.
    fn fetch_personal_refs(&self, path: &str) -> (Vec<JsonValue>, Vec<PersonalRecResourceRef>) {
        let downloader = self.downloader.lock().unwrap();
        if downloader.media_user_token().trim().is_empty() {
            return (Vec::new(), Vec::new());
        }
        let url = format!("{AMP_API_URL}{path}");
        match Self::fetch_amp_json(&downloader, &url, true, true, path) {
            Ok(Some(json)) => extract_personal_recommendation_refs(&json, 3),
            Ok(None) => (Vec::new(), Vec::new()),
            Err(err) => {
                warn!("Apple Music {path} failed: {err:?}");
                (Vec::new(), Vec::new())
            }
        }
    }

    /// Unpacks embedded songs and nested playlist/album/station refs into interleaved catalog tracks.
    fn unpack_personal_recommendations(
        &self,
        direct_values: Vec<JsonValue>,
        refs: Vec<PersonalRecResourceRef>,
    ) -> Vec<Song> {
        let mut groups: Vec<Vec<Song>> = Vec::new();
        let direct_songs: Vec<Song> = direct_values
            .iter()
            .filter_map(catalog_song_from_json)
            .collect();
        if !direct_songs.is_empty() {
            groups.push(direct_songs);
        }

        for resource_ref in refs {
            match resource_ref {
                PersonalRecResourceRef::Playlist(id) => match self.get_playlist_songs(&id, None) {
                    Ok((songs, _)) if !songs.is_empty() => {
                        groups.push(songs.into_iter().take(10).collect());
                    }
                    Ok(_) => {}
                    Err(err) => {
                        warn!("Failed to unpack recommended playlist {id}: {err:?}");
                    }
                },
                PersonalRecResourceRef::Album(id) | PersonalRecResourceRef::LibraryAlbum(id) => {
                    match self.get_album_songs(&id, None) {
                        Ok((songs, _)) if !songs.is_empty() => {
                            groups.push(songs.into_iter().take(8).collect());
                        }
                        Ok(_) => {}
                        Err(err) => {
                            warn!("Failed to unpack recommended album {id}: {err:?}");
                        }
                    }
                }
                PersonalRecResourceRef::Station(id) => {
                    let downloader = self.downloader.lock().unwrap();
                    let url = format!(
                        "{AMP_API_URL}/v1/catalog/{}/stations/{id}/next-tracks?limit=10",
                        downloader.store_front()
                    );
                    match Self::fetch_amp_json(
                        &downloader,
                        &url,
                        true,
                        true,
                        &format!("station {id}"),
                    ) {
                        Ok(Some(json)) => {
                            let songs: Vec<Song> = json
                                .get("data")
                                .and_then(JsonValue::as_array)
                                .map(|items| {
                                    items.iter().filter_map(catalog_song_from_json).collect()
                                })
                                .unwrap_or_default();
                            if !songs.is_empty() {
                                groups.push(songs);
                            }
                        }
                        Ok(None) => {}
                        Err(err) => {
                            warn!("Failed to unpack recommended station {id}: {err:?}");
                        }
                    }
                }
            }
        }

        interleave_groups(groups)
    }

    /// Fetches personalized Apple Music recommendations, falling back to heavy rotation if empty.
    pub fn get_personal_recommendations(&self) -> MoosyncResult<Vec<Song>> {
        if !self.has_user_token() {
            return Ok(Vec::new());
        }
        let (direct_values, refs) = self.fetch_personal_refs("/v1/me/recommendations?limit=10");
        let primary = self.unpack_personal_recommendations(direct_values, refs);
        if !primary.is_empty() {
            return Ok(primary);
        }

        let (heavy_direct, heavy_refs) =
            self.fetch_personal_refs("/v1/me/history/heavy-rotation?limit=10");
        Ok(self.unpack_personal_recommendations(heavy_direct, heavy_refs))
    }

    /// Fetches catalog charts as a last-resort cold-start or sparse fallback.
    pub fn get_charts(&self) -> MoosyncResult<Vec<Song>> {
        let downloader = self.downloader.lock().unwrap();
        let songs = block_on(downloader.get_charts())
            .map_err(|e| format!("Failed to fetch charts: {:?}", e))?;
        Ok(songs.iter().map(song_from_ramdl).collect())
    }

    pub fn get_playback_details(
        &self,
        song_id: &str,
    ) -> MoosyncResult<(String, Option<WidevineConfig>, Option<Duration>)> {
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

        let (stream_url, widevine) = if let Some((resolved_url, pssh_uri)) = m3u8_res {
            let pssh_box = wrap_pssh_box_from_uri(&pssh_uri)?;
            let license_headers: HashMap<String, String> = downloader
                .headers()
                .iter()
                .filter_map(|(name, value)| {
                    value
                        .to_str()
                        .ok()
                        .map(|val| (name.as_str().to_string(), val.to_string()))
                })
                .collect();
            let extra_body = json!({
                "key-system": "com.widevine.alpha",
                "uri": pssh_uri,
                "adamId": song_id,
                "isLibrary": false,
                "user-initiated": true,
            })
            .to_string();
            let config = WidevineConfig {
                license_url: LICENSE_API_URL.to_string(),
                license_headers,
                pssh: Some(pssh_box),
                json_license: Some(WidevineJsonLicense {
                    challenge_field: Some("challenge".to_string()),
                    extra_body: Some(extra_body),
                    license_path: Some("license".to_string()),
                }),
                server_certificate: None,
            };
            (resolved_url, Some(config))
        } else {
            (asset.url.clone(), None)
        };

        Ok((stream_url, widevine, duration))
    }
}
