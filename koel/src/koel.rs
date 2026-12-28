use moosync_edk::{
    api, info,
    types::{
        Album, Artist, ExtensionAccountDetail, Genre, InnerSong, PlaybackUrl, Playlist,
        PreferenceData, RequestedPlaylistSongsResponse, SearchResult, SetAccountRequest,
        SetPreferenceRequest, SetSecureRequest, Song, GetPreferenceRequest, GetSecureRequest,
    },
};
use serde_json::{Value, json};
use std::default::Default;

use crate::error::KoelError;
use crate::pagination::{
    KOEL_SLICE_PAGE_SIZE, KoelPageToken, PaginatedEnvelope, SongListResponse,
    paginate_flat_songs, parse_koel_page_token,
};
use crate::utils::{
    KoelSong, parse_albums, parse_artists, parse_playlists, parse_queryable_songs,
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
    fn send_json_request<T: serde::de::DeserializeOwned>(
        &self,
        method: reqwest::Method,
        endpoint: &str,
        use_auth: bool,
        body: Option<&serde_json::Value>,
        error: KoelError,
    ) -> Result<T, KoelError> {
        let url = if endpoint.starts_with("http") {
            endpoint.to_string()
        } else {
            format!(
                "{}/{}",
                self.koel_url.trim_end_matches('/'),
                endpoint.trim_start_matches('/')
            )
        };
        let mut req = moosync_edk::http::HttpRequest::new(url.clone()).method(method.as_str());
        if use_auth {
            let token = self.token.as_ref().ok_or(KoelError::MissingToken)?;
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        if let Some(json_body) = body {
            let body_bytes = serde_json::to_vec(json_body)?;
            req = req
                .header("Content-Type", "application/json")
                .body(body_bytes);
        }
        let resp = moosync_edk::http::request(&req).map_err(|e| {
            moosync_edk::error!("HTTP request to {} failed: {:?}", url, e);
            error.clone()
        })?;
        if !resp.is_success() {
            moosync_edk::error!(
                "HTTP request to {} returned non-success status {}",
                url,
                resp.status_code
            );
            return Err(error);
        }
        let data: T = serde_json::from_slice(&resp.body)?;
        Ok(data)
    }

    fn map_koel_song(&self, ks: &KoelSong) -> Song {
        Song {
            song: Some(InnerSong {
                id: ks.id.clone(),
                title: ks.title.clone(),
                lyrics: ks.lyrics.as_deref().and_then(crate::utils::string_to_lyrics),
                duration: crate::utils::f64_to_duration(ks.length),
                track_no: ks.track.map(|t| t as f64),
                year: ks.year.clone().map(|v| v.to_string()),
                song_cover_path_high: ks.album_cover.clone(),
                playback_url: ks.id.clone().map(|id| PlaybackUrl {
                    url: format!("extension://app.moosync.koel/{id}"),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            album: Some(Album {
                album_id: ks.album_id.clone(),
                album_name: ks.album_name.clone(),
                album_coverpath_high: ks.album_cover.clone(),
                year: ks.year.clone().map(|v| v.to_string()),
                ..Default::default()
            }),
            artists: vec![Artist {
                artist_id: ks.artist_id.clone(),
                artist_name: ks.artist_name.clone(),
                ..Default::default()
            }],
            genre: if let Some(genre) = ks.genre.clone() {
                if !genre.is_empty() {
                    vec![Genre {
                        genre_name: Some(genre),
                        ..Default::default()
                    }]
                } else {
                    vec![]
                }
            } else {
                vec![]
            },
            ..Default::default()
        }
    }
    pub fn new() -> Self {
        let koel_url = api::get_preference(GetPreferenceRequest {
            data: Some(PreferenceData {
                key: "koel_instance_url".to_string(),
                value: None,
            }),
        })
        .ok()
        .and_then(|resp| resp.data.and_then(|v| v.value.and_then(crate::utils::google_value_to_string)))
        .unwrap_or("http://localhost:8000".into());
        let mut s = Self {
            token: None,
            username: None,
            koel_url,
            paged_song_lists: Vec::new(),
        };
        if let Err(e) = s.login_and_get_token() {
            info!("Error getting token {}", e);
        }
        s
    }

    fn login_and_get_token(&mut self) -> Result<(), KoelError> {
        if self.token.is_some() {
            info!("Token already exists. Skipping...");
            return Ok(());
        }
        if let Some(url) = api::get_preference(GetPreferenceRequest {
            data: Some(PreferenceData {
                key: "koel_instance_url".to_string(),
                value: None,
            }),
        })
        .ok()
        .and_then(|resp| {
            resp.data
                .and_then(|v| v.value.and_then(crate::utils::google_value_to_string))
        }) {
            if !url.is_empty() {
                self.koel_url = url;
            }
        }
        let email = api::get_preference(GetPreferenceRequest {
            data: Some(PreferenceData {
                key: "koel_username".to_string(),
                value: None,
            }),
        })
        .ok()
        .and_then(|resp| resp.data.and_then(|v| v.value.and_then(crate::utils::google_value_to_string)));
        let password = api::get_secure(GetSecureRequest {
            data: Some(PreferenceData {
                key: "koel_password".to_string(),
                value: None,
            }),
        })
        .ok()
        .and_then(|resp| resp.data.and_then(|v| v.value.and_then(crate::utils::google_value_to_string)))
        .or_else(|| {
            api::get_preference(GetPreferenceRequest {
                data: Some(PreferenceData {
                    key: "koel_password".to_string(),
                    value: None,
                }),
            })
            .ok()
            .and_then(|resp| {
                resp.data
                    .and_then(|v| v.value.and_then(crate::utils::google_value_to_string))
            })
        });

        info!("Logging in {:?}", email);
        if email.is_none() || password.is_none() {
            return Err(KoelError::MissingToken);
        }
        let username = email.unwrap();
        let password = password.unwrap();

        let body = json!({
            "email": username,
            "password": password
        });
        let v: Value = self.send_json_request(
            reqwest::Method::POST,
            "api/me",
            false,
            Some(&body),
            KoelError::MissingToken,
        )?;

        if let Some(token) = v.get("token").and_then(|t| t.as_str()) {
            self.token = Some(token.to_string());
            info!("Setting token {:?}", self.token);
            self.sync_account()?;
            Ok(())
        } else {
            Err(KoelError::MissingToken)
        }
    }

    pub fn search(&mut self, term: String) -> Result<SearchResult, KoelError> {
        let url = format!("api/search?q={}", urlencoding::encode(&term));
        let v: serde_json::Value = self.send_json_request(
            reqwest::Method::GET,
            &url,
            true,
            None,
            KoelError::SearchFailure,
        )?;

        // Songs
        let songs = v
            .get("songs")
            .map(|s| {
                parse_queryable_songs(s)
                    .into_iter()
                    .map(|qs| Song {
                        song: Some(qs),
                        ..Default::default()
                    })
                    .collect()
            })
            .unwrap_or_default();

        // Artists
        let artists = v.get("artists").map(parse_artists).unwrap_or_default();

        // Albums
        let albums = v.get("albums").map(parse_albums).unwrap_or_default();

        Ok(SearchResult {
            songs,
            artists,
            albums,
            ..Default::default()
        })
    }

    pub fn koel_url(&self) -> &str {
        &self.koel_url
    }

    pub fn get_song_by_id(&mut self, song_id: &str) -> Result<Option<Song>, KoelError> {
        let trimmed = song_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let api_url = format!("api/songs/{trimmed}");
        let ks: KoelSong = self.send_json_request(
            reqwest::Method::GET,
            &api_url,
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
        let api_url = format!("api/albums/{trimmed}");
        if let Ok(val) = self.send_json_request::<serde_json::Value>(
            reqwest::Method::GET,
            &api_url,
            true,
            None,
            KoelError::SearchFailure,
        ) {
            let name = val.get("name").and_then(|v| v.as_str()).map(ToString::to_string);
            if name.is_some() {
                return Ok(Some(Album {
                    album_id: val
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string)
                        .or_else(|| Some(trimmed.to_string())),
                    album_name: name,
                    album_artist: val
                        .get("artist_name")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    album_coverpath_high: val
                        .get("cover")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    year: val.get("year").map(|v| v.to_string()),
                    ..Default::default()
                }));
            }
        }
        let songs = self.get_songs_by_album_id(trimmed, None)?.songs;
        Ok(songs.into_iter().next().and_then(|s| s.album))
    }

    pub fn get_artist_by_id(&mut self, artist_id: &str) -> Result<Option<Artist>, KoelError> {
        let trimmed = artist_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let api_url = format!("api/artists/{trimmed}");
        if let Ok(val) = self.send_json_request::<serde_json::Value>(
            reqwest::Method::GET,
            &api_url,
            true,
            None,
            KoelError::SearchFailure,
        ) {
            let name = val.get("name").and_then(|v| v.as_str()).map(ToString::to_string);
            if name.is_some() {
                return Ok(Some(Artist {
                    artist_id: val
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string)
                        .or_else(|| Some(trimmed.to_string())),
                    artist_name: name,
                    artist_coverpath: val
                        .get("image")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    ..Default::default()
                }));
            }
        }
        let songs = self.get_songs_by_artist_id(trimmed, None)?.songs;
        Ok(songs.into_iter().next().and_then(|s| s.artists.into_iter().next()))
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
        let api_url = format!("api/playlists/{trimmed}");
        let val: serde_json::Value = self.send_json_request(
            reqwest::Method::GET,
            &api_url,
            true,
            None,
            KoelError::PlaylistError,
        )?;
        let Some(name) = val.get("name").and_then(|v| v.as_str()) else {
            return Ok(None);
        };
        Ok(Some(Playlist {
            playlist_id: val
                .get("id")
                .map(|v| v.to_string().replace('"', ""))
                .or_else(|| Some(trimmed.to_string())),
            playlist_name: name.to_string(),
            extension: Some("koel".to_string()),
            library_item: Some(true),
            ..Default::default()
        }))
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
            self.send_json_request(reqwest::Method::GET, &url, true, None, err)?;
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
        let _ = api::set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "koel".into(),
                package_name: "koel".into(),
                name: "Koel".into(),
                bg_color: "#2196f3".into(),
                icon: "".into(),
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
            let _ = api::set_preference(SetPreferenceRequest {
                data: Some(PreferenceData {
                    key: "koel_username".to_string(),
                    value: None,
                }),
            });
            let _ = api::set_secure(SetSecureRequest {
                data: Some(PreferenceData {
                    key: "koel_password".to_string(),
                    value: None,
                }),
            });
            self.token = None;
            self.paged_song_lists.clear();
            self.sync_account()?;
            return Ok("".into());
        }

        self.login_and_get_token()?;
        Ok("".into())
    }

    pub fn get_playlists(&mut self) -> Result<Vec<Playlist>, KoelError> {
        let v: serde_json::Value = self.send_json_request(
            reqwest::Method::GET,
            "api/playlists",
            true,
            None,
            KoelError::PlaylistError,
        )?;
        // Koel returns either { "playlists": [...] } or just an array
        let playlists = v
            .get("playlists")
            .or(Some(&v))
            .ok_or(KoelError::Other("Missing playlists field".into()))?;

        let mut result: Vec<Playlist> = parse_playlists(playlists);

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

        info!("Got page {}, {:?}", page, next_page_token);

        let url = format!("api/songs?page={page}");
        let songs_response: PaginatedEnvelope<KoelSong> = self.send_json_request(
            reqwest::Method::GET,
            &url,
            true,
            None,
            KoelError::SearchFailure,
        )?;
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
            Ok(format!("{}/play/{}?t={}", self.koel_url, id, token))
        } else {
            Err(KoelError::MissingToken)
        }
    }

    /// Search for an album by name, and if an exact match is found,
    /// return its songs (with pagination support if available) and the next page token.
    pub fn get_songs_by_album_name(
        &mut self,
        album_name: &str,
        next_page_token: Option<String>,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        // 1. Search for the album
        let search_result = self.search(album_name.to_string())?;
        let album = search_result
            .albums
            .iter()
            .find(|a| a.album_name.as_deref() == Some(album_name));
        let album_id = match album.and_then(|a| a.album_id.clone()) {
            Some(id) => id,
            None => {
                // No exact match found
                return Ok(RequestedPlaylistSongsResponse {
                    songs: vec![],
                    next_page_token: None,
                });
            }
        };

        self.get_songs_by_album_id(&album_id, next_page_token)
    }

    /// Search for an artist by name, and if an exact match is found,
    /// return their songs (with pagination support if available) and the next page token.
    pub fn get_songs_by_artist_name(
        &mut self,
        artist_name: &str,
        next_page_token: Option<String>,
    ) -> Result<RequestedPlaylistSongsResponse, KoelError> {
        // 1. Search for the artist
        let search_result = self.search(artist_name.to_string())?;
        let artist = search_result
            .artists
            .iter()
            .find(|a| a.artist_name.as_deref() == Some(artist_name));
        let artist_id = match artist.and_then(|a| a.artist_id.clone()) {
            Some(id) => id,
            None => {
                // No exact match found
                return Ok(RequestedPlaylistSongsResponse {
                    songs: vec![],
                    next_page_token: None,
                });
            }
        };

        self.get_songs_by_artist_id(&artist_id, next_page_token)
    }
}
