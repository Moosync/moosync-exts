use moosync_edk::{
    api::{self, get_secure_or_pref, is_online},
    error,
    http::{HttpRequest, request},
    info,
    types::{
        Album, Artist, ExtensionAccountDetail, Genre, Playlist, RequestedPlaylistSongsResponse,
        SearchResult, SetAccountRequest, Song,
    },
    warn,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::KoelError;
use crate::pagination::{
    KOEL_SLICE_PAGE_SIZE, KoelPageToken, PaginatedEnvelope, SongListResponse, paginate_flat_songs,
    parse_koel_page_token,
};
use crate::utils::{
    KoelAlbum, KoelArtist, KoelPlaylist, KoelPlaylistsResponse, KoelSearchResponse, KoelSong,
    extract_overview_songs, map_album, map_artist, map_inner_song, map_playlist,
};

const MAX_PAGED_SONG_LISTS: usize = 4;

pub struct KoelClient {
    pub token: Option<String>,
    pub koel_url: String,
    username: Option<String>,
    paged_song_lists: Vec<(String, Vec<Song>)>,
}

impl Default for KoelClient {
    fn default() -> Self {
        Self::new()
    }
}

impl KoelClient {
    /// Builds a Koel HTTP request with optional bearer auth and JSON body.
    fn build_request(
        &self,
        method: &str,
        endpoint: &str,
        use_auth: bool,
        body: Option<&Value>,
    ) -> Result<(String, HttpRequest), KoelError> {
        let url = if endpoint.starts_with("http") {
            endpoint.to_string()
        } else {
            format!(
                "{}/{}",
                self.koel_url.trim_end_matches('/'),
                endpoint.trim_start_matches('/')
            )
        };
        let mut req = HttpRequest::new(url.clone()).method(method);
        if use_auth {
            let token = self.token.as_ref().ok_or(KoelError::MissingToken)?;
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        if let Some(json_body) = body {
            let payload = serde_json::to_vec(json_body)?;
            req = req
                .header("Content-Type", "application/json")
                .body(payload);
        }
        Ok((url, req))
    }

    /// Sends a Koel HTTP request and deserializes its JSON response body.
    fn send_json_request<T: DeserializeOwned>(
        &self,
        method: &str,
        endpoint: &str,
        use_auth: bool,
        body: Option<&Value>,
        err_kind: KoelError,
    ) -> Result<T, KoelError> {
        let (url, req) = self.build_request(method, endpoint, use_auth, body)?;
        let resp = request(&req).map_err(|e| {
            error!("HTTP request to {url} failed: {e:?}");
            err_kind.clone()
        })?;
        if !resp.is_success() {
            error!("HTTP request to {url} returned non-success status {}", resp.status_code);
            return Err(err_kind);
        }
        Ok(serde_json::from_slice(&resp.body)?)
    }

    /// Sends an HTTP request that validates a 2xx status code without parsing a JSON body.
    fn send_status_request(
        &self,
        method: &str,
        endpoint: &str,
        use_auth: bool,
        body: Option<&Value>,
        err_kind: KoelError,
    ) -> Result<(), KoelError> {
        let (url, req) = self.build_request(method, endpoint, use_auth, body)?;
        let resp = request(&req).map_err(|e| {
            error!("HTTP request to {url} failed: {e:?}");
            err_kind.clone()
        })?;
        if !resp.is_success() {
            error!("HTTP request to {url} returned non-success status {}", resp.status_code);
            return Err(err_kind);
        }
        Ok(())
    }

    fn map_koel_song(&self, ks: &KoelSong) -> Song {
        Song {
            song: Some(map_inner_song(ks)),
            album: Some(Album {
                album_id: ks.album_id.clone(),
                album_name: ks.album_name.clone(),
                album_coverpath_high: ks.album_cover.clone(),
                year: ks.year.as_ref().map(ToString::to_string),
                ..Default::default()
            }),
            artists: vec![Artist {
                artist_id: ks.artist_id.clone(),
                artist_name: ks.artist_name.clone(),
                ..Default::default()
            }],
            genre: ks
                .genre
                .as_deref()
                .filter(|g| !g.is_empty())
                .map(|g| {
                    vec![Genre {
                        genre_name: Some(g.to_string()),
                        ..Default::default()
                    }]
                })
                .unwrap_or_default(),
        }
    }

    pub fn new() -> Self {
        let koel_url = api::get_preference::<String>("koel_instance_url")
            .ok()
            .flatten()
            .unwrap_or_else(|| "http://localhost:8000".into());
        let mut s = Self {
            token: None,
            username: None,
            koel_url,
            paged_song_lists: Vec::new(),
        };
        if is_online()
            && let Err(e) = s.login_and_get_token()
        {
            info!("Error getting token {e}");
        }
        s
    }

    fn login_and_get_token(&mut self) -> Result<(), KoelError> {
        if self.token.is_some() {
            info!("Token already exists. Skipping...");
            return Ok(());
        }
        if let Ok(Some(url)) = api::get_preference::<String>("koel_instance_url")
            && !url.is_empty()
        {
            self.koel_url = url;
        }
        let email = api::get_preference::<String>("koel_username").ok().flatten();
        let password = get_secure_or_pref("koel_password");

        info!("Logging in {email:?}");
        let (Some(username), Some(password)) = (email, password) else {
            return Err(KoelError::MissingToken);
        };

        let body = json!({
            "email": username,
            "password": password
        });
        let v: Value = self.send_json_request(
            "POST",
            "api/me",
            false,
            Some(&body),
            KoelError::MissingToken,
        )?;

        if let Some(token) = v.get("token").and_then(Value::as_str) {
            self.token = Some(token.to_string());
            self.sync_account()?;
            Ok(())
        } else {
            Err(KoelError::MissingToken)
        }
    }

    pub fn search(&mut self, term: String) -> Result<SearchResult, KoelError> {
        let url = format!("api/search?q={}", urlencoding::encode(&term));
        let parsed: KoelSearchResponse =
            self.send_json_request("GET", &url, true, None, KoelError::SearchFailure)?;

        Ok(SearchResult {
            songs: parsed
                .songs
                .iter()
                .map(|ks| self.map_koel_song(ks))
                .collect(),
            artists: parsed
                .artists
                .into_iter()
                .map(|a| map_artist(a, None))
                .collect(),
            albums: parsed
                .albums
                .into_iter()
                .map(|a| map_album(a, None))
                .collect(),
            ..Default::default()
        })
    }

    /// Increments Koel's play count and best-effort triggers Koel's Last.fm scrobble endpoint.
    pub fn scrobble(&self, song_id: &str, timestamp: u64) -> Result<(), KoelError> {
        let play_body = json!({ "song": song_id });
        let _: Value = self.send_json_request(
            "POST",
            "api/interaction/play",
            true,
            Some(&play_body),
            KoelError::Other("Failed to record Koel play interaction".to_string()),
        )?;

        let scrobble_body = json!({ "timestamp": timestamp });
        if let Err(err) = self.send_status_request(
            "POST",
            &format!("api/{song_id}/scrobble"),
            true,
            Some(&scrobble_body),
            KoelError::Other("Failed to scrobble track on Koel".to_string()),
        ) {
            warn!("Best-effort Koel Last.fm scrobble failed for {song_id}: {err}");
        }
        Ok(())
    }

    /// Fetches overview songs from Koel v6/v7 `GET /api/overview` for recommendation fallback.
    pub fn get_overview_songs(&self) -> Result<Vec<Song>, KoelError> {
        let overview: Value = self.send_json_request(
            "GET",
            "api/overview",
            true,
            None,
            KoelError::SearchFailure,
        )?;
        let songs = extract_overview_songs(&overview)
            .iter()
            .map(|ks| self.map_koel_song(ks))
            .collect();
        Ok(songs)
    }

    pub fn koel_url(&self) -> &str {
        &self.koel_url
    }

    pub fn get_song_by_id(&mut self, song_id: &str) -> Result<Option<Song>, KoelError> {
        let trimmed = song_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let ks: KoelSong = self.send_json_request(
            "GET",
            &format!("api/songs/{trimmed}"),
            true,
            None,
            KoelError::SearchFailure,
        )?;
        Ok(Some(self.map_koel_song(&ks)))
    }

    pub fn get_album_by_id(&mut self, album_id: &str) -> Result<Option<Album>, KoelError> {
        let trimmed = album_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if let Ok(ka) = self.send_json_request::<KoelAlbum>(
            "GET",
            &format!("api/albums/{trimmed}"),
            true,
            None,
            KoelError::SearchFailure,
        ) && ka.name.is_some()
        {
            return Ok(Some(map_album(ka, Some(trimmed))));
        }
        let songs = self.get_songs_by_album_id(trimmed, None)?.songs;
        Ok(songs.into_iter().next().and_then(|s| s.album))
    }

    pub fn get_artist_by_id(&mut self, artist_id: &str) -> Result<Option<Artist>, KoelError> {
        let trimmed = artist_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if let Ok(ka) = self.send_json_request::<KoelArtist>(
            "GET",
            &format!("api/artists/{trimmed}"),
            true,
            None,
            KoelError::SearchFailure,
        ) && ka.name.is_some()
        {
            return Ok(Some(map_artist(ka, Some(trimmed))));
        }
        let songs = self.get_songs_by_artist_id(trimmed, None)?.songs;
        Ok(songs
            .into_iter()
            .next()
            .and_then(|s| s.artists.into_iter().next()))
    }

    pub fn get_playlist_by_id(&mut self, playlist_id: &str) -> Result<Option<Playlist>, KoelError> {
        let trimmed = playlist_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if let Ok(playlists) = self.get_playlists()
            && let Some(found) = playlists
                .into_iter()
                .find(|p| p.playlist_id.as_deref() == Some(trimmed))
        {
            return Ok(Some(found));
        }
        let pl: KoelPlaylist = self.send_json_request(
            "GET",
            &format!("api/playlists/{trimmed}"),
            true,
            None,
            KoelError::PlaylistError,
        )?;
        if pl.name.is_none() {
            return Ok(None);
        }
        Ok(Some(map_playlist(pl, Some(trimmed))))
    }

    fn get_cached_song_list(&self, key: &str) -> Option<&[Song]> {
        self.paged_song_lists
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, songs)| songs.as_slice())
    }

    fn put_cached_song_list(&mut self, key: String, songs: Vec<Song>) {
        if let Some(pos) = self.paged_song_lists.iter().position(|(k, _)| k == &key) {
            self.paged_song_lists.remove(pos);
        }
        self.paged_song_lists.push((key, songs));
        if self.paged_song_lists.len() > MAX_PAGED_SONG_LISTS {
            self.paged_song_lists.remove(0);
        }
    }

    fn fetch_song_collection(
        &mut self,
        cache_key: &str,
        base_path: &str,
        include_page_on_first: bool,
        page_token: Option<String>,
        refresh: bool,
        err: KoelError,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        let parsed = parse_koel_page_token(page_token.as_deref());
        let (url, current_page, slice_offset) = match parsed {
            KoelPageToken::Offset(offset) => {
                if !refresh
                    && let Some(cached) = self.get_cached_song_list(cache_key)
                {
                    let (songs, next_page_token) =
                        paginate_flat_songs(cached.to_vec(), offset, KOEL_SLICE_PAGE_SIZE);
                    return Ok(RequestedPlaylistSongsResponse {
                        songs,
                        next_page_token,
                    });
                }
                let url = if include_page_on_first {
                    format!("{base_path}?page=1")
                } else {
                    base_path.to_string()
                };
                (url, 1, offset)
            }
            KoelPageToken::First => {
                let url = if include_page_on_first {
                    format!("{base_path}?page=1")
                } else {
                    base_path.to_string()
                };
                (url, 1, 0)
            }
            KoelPageToken::ServerPage(page) => (format!("{base_path}?page={page}"), page, 0),
        };

        let resp: SongListResponse<KoelSong> =
            self.send_json_request("GET", &url, true, None, err)?;
        match resp {
            SongListResponse::Paginated(envelope) => {
                let has_more = envelope.has_more();
                let songs: Vec<Song> = envelope
                    .data
                    .iter()
                    .map(|ks| self.map_koel_song(ks))
                    .collect();
                let next_page_token = has_more.then(|| format!("page:{}", current_page + 1));
                Ok(RequestedPlaylistSongsResponse {
                    songs,
                    next_page_token,
                })
            }
            SongListResponse::Flat(koel_songs) => {
                let all_songs: Vec<Song> =
                    koel_songs.iter().map(|ks| self.map_koel_song(ks)).collect();
                self.put_cached_song_list(cache_key.to_string(), all_songs.clone());
                let (songs, next_page_token) =
                    paginate_flat_songs(all_songs, slice_offset, KOEL_SLICE_PAGE_SIZE);
                Ok(RequestedPlaylistSongsResponse {
                    songs,
                    next_page_token,
                })
            }
        }
    }

    pub fn get_songs_by_album_id(
        &mut self,
        album_id: &str,
        next_page_token: Option<String>,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        self.fetch_song_collection(
            &format!("album:{album_id}"),
            &format!("api/albums/{album_id}/songs"),
            true,
            next_page_token,
            false,
            KoelError::SearchFailure,
        )
    }

    pub fn get_songs_by_artist_id(
        &mut self,
        artist_id: &str,
        next_page_token: Option<String>,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        self.fetch_song_collection(
            &format!("artist:{artist_id}"),
            &format!("api/artists/{artist_id}/songs"),
            true,
            next_page_token,
            false,
            KoelError::SearchFailure,
        )
    }

    pub fn sync_account(&self) -> Result<(), KoelError> {
        if self.token.is_none() && !is_online() {
            return Ok(());
        }
        let _ = api::set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "koel".into(),
                package_name: "koel".into(),
                name: "Koel".into(),
                bg_color: "#2196f3".into(),
                icon: String::new(),
                logged_in: self.token.is_some(),
                username: self.username.clone(),
            }),
        });
        Ok(())
    }

    pub fn is_logged_in(&self) -> bool {
        self.token.is_some()
    }

    pub fn perform_account_login(&mut self, login_status: bool) -> Result<String, KoelError> {
        if !login_status {
            let _ = api::delete_preference("koel_username");
            let _ = api::delete_secure("koel_password");
            self.token = None;
            self.paged_song_lists.clear();
            self.sync_account()?;
            return Ok(String::new());
        }

        self.login_and_get_token()?;
        Ok(String::new())
    }

    pub fn get_playlists(&mut self) -> Result<Vec<Playlist>, KoelError> {
        let resp: KoelPlaylistsResponse =
            self.send_json_request("GET", "api/playlists", true, None, KoelError::PlaylistError)?;
        let mut result: Vec<Playlist> = resp
            .into_vec()
            .into_iter()
            .map(|p| map_playlist(p, None))
            .collect();

        result.insert(
            0,
            Playlist {
                playlist_id: Some("all_songs".into()),
                playlist_name: "All songs".into(),
                ..Default::default()
            },
        );
        Ok(result)
    }

    pub fn get_playlist_content(
        &mut self,
        playlist_id: &str,
        next_page_token: Option<String>,
        refresh: bool,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        if playlist_id == "all_songs" {
            return self.get_all_songs(next_page_token);
        }

        self.fetch_song_collection(
            &format!("playlist:{playlist_id}"),
            &format!("api/playlists/{playlist_id}/songs"),
            false,
            next_page_token,
            refresh,
            KoelError::PlaylistContentError,
        )
    }

    pub fn get_all_songs(
        &mut self,
        next_page_token: Option<String>,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        let page = match parse_koel_page_token(next_page_token.as_deref()) {
            KoelPageToken::ServerPage(p) => p,
            _ => 1,
        };

        let url = format!("api/songs?page={page}");
        let songs_response: PaginatedEnvelope<KoelSong> =
            self.send_json_request("GET", &url, true, None, KoelError::SearchFailure)?;
        let has_more = songs_response.has_more();
        let songs: Vec<Song> = songs_response
            .data
            .iter()
            .map(|ks| self.map_koel_song(ks))
            .collect();
        let next_page_token = has_more.then(|| format!("page:{}", page + 1));
        Ok(RequestedPlaylistSongsResponse {
            songs,
            next_page_token,
        })
    }

    pub fn handle_custom_request(&self, url: String) -> Result<String, KoelError> {
        let id = url.replace("extension://app.moosync.koel/", "");
        if let Some(token) = &self.token {
            Ok(format!("{}/play/{id}?t={token}", self.koel_url))
        } else {
            Err(KoelError::MissingToken)
        }
    }

    pub fn get_songs_by_album_name(
        &mut self,
        album_name: &str,
        next_page_token: Option<String>,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        let search_result = self.search(album_name.to_string())?;
        let Some(album_id) = search_result
            .albums
            .iter()
            .find(|a| a.album_name.as_deref() == Some(album_name))
            .and_then(|a| a.album_id.clone())
        else {
            return Ok(RequestedPlaylistSongsResponse {
                songs: vec![],
                next_page_token: None,
            });
        };

        self.get_songs_by_album_id(&album_id, next_page_token)
    }

    pub fn get_songs_by_artist_name(
        &mut self,
        artist_name: &str,
        next_page_token: Option<String>,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        let search_result = self.search(artist_name.to_string())?;
        let Some(artist_id) = search_result
            .artists
            .iter()
            .find(|a| a.artist_name.as_deref() == Some(artist_name))
            .and_then(|a| a.artist_id.clone())
        else {
            return Ok(RequestedPlaylistSongsResponse {
                songs: vec![],
                next_page_token: None,
            });
        };

        self.get_songs_by_artist_id(&artist_id, next_page_token)
    }
}
