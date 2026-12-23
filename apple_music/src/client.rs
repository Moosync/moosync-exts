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

use crate::utils::{
    album_from_search, artist_from_search, library_playlist_from_json, library_song_from_json,
    playlist_from_search, resolve_m3u8_stream, song_from_ramdl, song_from_search,
};

const MUSIC_USER_TOKEN_HEADER: &str = "Music-User-Token";
const DEFAULT_USERNAME: &str = "Apple Music User";
const MAX_ME_PAGES: usize = 20;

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
        !self.downloader.lock().unwrap().media_user_token().is_empty()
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

    fn get_me_paginated_items(
        downloader: &AppleMusicDownloader,
        initial_path: &str,
    ) -> MoosyncResult<Vec<JsonValue>> {
        let token = downloader.media_user_token();
        if token.is_empty() {
            return Err("Not logged in".into());
        }

        let mut items = Vec::new();
        let mut next_path = Some(initial_path.to_string());
        let mut page = 0usize;

        while let Some(path) = next_path.take() {
            if page >= MAX_ME_PAGES {
                break;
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
            if page == 0 && status == reqwest::StatusCode::NOT_FOUND {
                return Ok(Vec::new());
            }
            if !status.is_success() {
                let body = block_on(resp.text()).unwrap_or_default();
                return Err(format!("Apple Music {path} returned {status}: {body}").into());
            }
            let json = block_on(resp.json::<JsonValue>())
                .map_err(|e| format!("Failed to parse JSON from {path}: {e}"))?;
            if let Some(data) = json["data"].as_array() {
                items.extend(data.iter().cloned());
            }
            next_path = json["next"]
                .as_str()
                .map(str::trim)
                .filter(|s| s.starts_with('/'))
                .map(ToString::to_string);
            page += 1;
        }

        Ok(items)
    }

    pub fn get_playlists(&self) -> MoosyncResult<Vec<Playlist>> {
        let downloader = self.downloader.lock().unwrap();
        let items = Self::get_me_paginated_items(&downloader, "/v1/me/library/playlists?limit=100")?;
        let playlists = items.iter().filter_map(library_playlist_from_json).collect();
        Ok(playlists)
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

    pub fn get_album_songs(&self, id: &str) -> MoosyncResult<Vec<Song>> {
        let downloader = self.downloader.lock().unwrap();
        let tracks = block_on(downloader.get_album_tracks(id))
            .map_err(|e| format!("Failed to fetch album tracks: {:?}", e))?;
        Ok(tracks.iter().map(song_from_ramdl).collect())
    }

    pub fn get_playlist_songs(&self, id: &str) -> MoosyncResult<Vec<Song>> {
        let downloader = self.downloader.lock().unwrap();
        if id.starts_with("p.") {
            let path = format!("/v1/me/library/playlists/{id}/tracks?limit=100");
            let items = Self::get_me_paginated_items(&downloader, &path)?;
            let songs = items.iter().filter_map(library_song_from_json).collect();
            return Ok(songs);
        }

        let tracks = block_on(downloader.get_playlist_tracks(id))
            .map_err(|e| format!("Failed to fetch playlist tracks: {:?}", e))?;
        Ok(tracks.iter().map(song_from_ramdl).collect())
    }

    pub fn get_artist_songs(&self, id: &str) -> MoosyncResult<Vec<Song>> {
        let downloader = self.downloader.lock().unwrap();
        let songs = block_on(downloader.get_artist_top_songs(id))
            .map_err(|e| format!("Failed to fetch artist top songs: {:?}", e))?;
        Ok(songs.iter().map(song_from_ramdl).collect())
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
        info!("Resolving playback details for song: {}", song_id);

        // 1. Try actual WebPlayback endpoint and DRM decryption keys:
        match block_on(downloader.get_webplayback(song_id)) {
            Ok(webplayback) => {
                let asset = webplayback.song_list.first().and_then(|s| {
                    s.assets
                        .iter()
                        .find(|t| t.flavor == "28:ctrp256")
                        .or_else(|| s.assets.iter().find(|t| t.flavor == "32:ctrp64"))
                });

                if let Some(asset) = asset {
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
                        let key = match block_on(downloader.get_decryption_key(&stream_info, song_id))
                        {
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

                    return Ok((stream_url, drm_key, duration));
                }
            }
            Err(e) => {
                warn!(
                    "Webplayback resolution failed for {}: {:?}. Trying catalog preview.",
                    song_id, e
                );
            }
        }

        // 2. Fallback to catalog preview stream URL:
        let song = block_on(downloader.get_songs(song_id))
            .map_err(|e| format!("Failed to get song {}: {:?}", song_id, e))?;
        let preview_url = song
            .attributes
            .previews
            .first()
            .map(|p| p.url.clone())
            .ok_or_else(|| format!("No playback or preview URL available for song {}", song_id))?;
        let duration = Some(Duration::from_millis(song.attributes.duration_in_millis));

        Ok((preview_url, None, duration))
    }
}
