use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use chrono::Utc;
use moosync_edk::cache::{get_cache, set_cache_with_ttl};
use moosync_edk::types::{
    Album, Artist, InnerSong, PlaybackUrl, Playlist, SearchResult, Song, SongType,
};
use moosync_edk::{info, warn};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::errors::SpotApiError;
use crate::recommendations_helper::{
    accept_unique_recommendation, extract_spotify_raw_id, format_song_identity_key,
};
use crate::spotapi_helpers::{
    decode_totp_secret, extract_query_hashes, extract_search_chunk_url, extract_totp_secret,
    extract_web_player_js_url, generate_totp_at,
};
use crate::utils::Pagination;

const CHROME_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const WEB_SESSION_CACHE_KEY: &str = "spotapi:web_session";

const OPEN_SPOTIFY_URL: &str = "https://open.spotify.com/";
const CLIENT_TOKEN_URL: &str = "https://clienttoken.spotify.com/v1/clienttoken";
const PATHFINDER_URL: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
const EXTEND_PLAYLIST_URL: &str = "https://spclient.wg.spotify.com/playlistextender/extendp/";
const SEED_TO_PLAYLIST_BASE_URL: &str =
    "https://spclient.wg.spotify.com/inspiredby-mix/v2/seed_to_playlist/";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WebPlayerSession {
    access_token: String,
    client_id: String,
    client_token: String,
    expires_at_ms: i64,
    #[serde(default)]
    hashes: HashMap<String, String>,
    #[serde(default)]
    search_chunk_url: Option<String>,
}

#[derive(Serialize)]
struct ClientTokenRequest<'a> {
    client_data: ClientData<'a>,
}

#[derive(Serialize)]
struct ClientData<'a> {
    client_version: &'static str,
    client_id: &'a str,
    js_sdk_data: JsSdkData,
}

#[derive(Serialize)]
struct JsSdkData {
    device_brand: &'static str,
    device_model: &'static str,
    os: &'static str,
    os_version: &'static str,
    device_id: &'static str,
}

#[derive(Serialize)]
struct PathfinderRequest<'a, V: Serialize> {
    variables: &'a V,
    #[serde(rename = "operationName")]
    operation_name: &'static str,
    extensions: PathfinderExtensions<'a>,
}

#[derive(Serialize)]
struct PathfinderExtensions<'a> {
    #[serde(rename = "persistedQuery")]
    persisted_query: PersistedQuery<'a>,
}

#[derive(Serialize)]
struct PersistedQuery<'a> {
    version: u8,
    #[serde(rename = "sha256Hash")]
    sha256_hash: &'a str,
}

#[derive(Serialize)]
struct ExtendPlaylistRequest<'a> {
    #[serde(rename = "playlistURI")]
    playlist_uri: &'a str,
    #[serde(rename = "trackSkipIDs")]
    track_skip_ids: &'a [String],
    #[serde(rename = "numResults")]
    num_results: usize,
}

#[derive(Serialize)]
struct SearchDesktopVariables<'a> {
    #[serde(rename = "searchTerm")]
    search_term: &'a str,
    offset: u32,
    limit: u32,
    #[serde(rename = "numberOfTopResults")]
    number_of_top_results: u32,
    #[serde(rename = "includeAudiobooks")]
    include_audiobooks: bool,
    #[serde(rename = "includeArtistHasConcertsField")]
    include_artist_has_concerts_field: bool,
    #[serde(rename = "includePreReleases")]
    include_pre_releases: bool,
    #[serde(rename = "includeAlbumPreReleases")]
    include_album_pre_releases: bool,
    #[serde(rename = "includeAuthors")]
    include_authors: bool,
    #[serde(rename = "includeEpisodeContentRatingsV2")]
    include_episode_content_ratings_v2: bool,
}

#[derive(Serialize)]
struct GetTrackVariables<'a> {
    uri: &'a str,
}

#[derive(Serialize)]
struct GetAlbumVariables<'a> {
    uri: &'a str,
    locale: &'static str,
    offset: u32,
    limit: u32,
}

#[derive(Serialize)]
struct FetchPlaylistVariables<'a> {
    uri: &'a str,
    offset: u32,
    limit: u32,
    #[serde(rename = "enableWatchFeedEntrypoint")]
    enable_watch_feed_entrypoint: bool,
    #[serde(rename = "includeEpisodeContentRatingsV2")]
    include_episode_content_ratings_v2: bool,
}

#[derive(Serialize)]
struct ArtistOverviewVariables<'a> {
    uri: &'a str,
    locale: &'static str,
}

#[derive(Debug, Deserialize)]
struct OpenTokenResponse {
    #[serde(rename = "accessToken")]
    access_token: String,
    #[serde(rename = "clientId")]
    client_id: String,
    #[serde(rename = "accessTokenExpirationTimestampMs")]
    expires_at_ms: i64,
}

#[derive(Debug, Deserialize)]
struct ClientTokenResponse {
    granted_token: GrantedToken,
}

#[derive(Debug, Deserialize)]
struct GrantedToken {
    token: String,
}

#[derive(Debug, Deserialize)]
struct RadioResponse {
    #[serde(rename = "mediaItems", default)]
    media_items: Vec<RadioMediaItem>,
}

#[derive(Debug, Deserialize)]
struct RadioMediaItem {
    uri: String,
}

#[derive(Debug, Deserialize)]
struct ExtendPlaylistResponse {
    #[serde(rename = "recommendedTracks", default)]
    recommended_tracks: Vec<ExtendTrack>,
}

#[derive(Debug, Deserialize)]
struct ExtendTrack {
    id: String,
    #[serde(rename = "originalId")]
    original_id: Option<String>,
    name: String,
    #[serde(default)]
    artists: Vec<ExtendArtist>,
    album: Option<ExtendAlbum>,
    #[serde(default)]
    duration: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct ExtendArtist {
    id: Option<String>,
    name: String,
}

#[derive(Debug, Deserialize)]
struct ExtendAlbum {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "largeImageUrl")]
    large_image_url: Option<String>,
    #[serde(rename = "imageUrl")]
    image_url: Option<String>,
}

#[derive(Debug)]
pub struct SpotApi {
    http: Client,
    session: Mutex<Option<WebPlayerSession>>,
}

impl Default for SpotApi {
    fn default() -> Self {
        Self::new()
    }
}

impl SpotApi {
    pub fn new() -> Self {
        Self {
            http: Client::new(),
            session: Mutex::new(None),
        }
    }

    fn clear_session(&self) {
        if let Ok(mut guard) = self.session.lock() {
            *guard = None;
        }
    }

    fn save_session(&self, session: &WebPlayerSession) {
        let now_ms = Utc::now().timestamp_millis();
        if let Ok(mut guard) = self.session.lock() {
            *guard = Some(session.clone());
        }
        let ttl_secs = ((session.expires_at_ms - now_ms) / 1000).max(60) as u64;
        if let Ok(serialized) = serde_json::to_string(session) {
            let _ = set_cache_with_ttl(WEB_SESSION_CACHE_KEY.into(), &serialized, Some(ttl_secs));
        }
    }

    async fn ensure_session(&self) -> Result<WebPlayerSession, SpotApiError> {
        let now_ms = Utc::now().timestamp_millis();
        if let Ok(guard) = self.session.lock()
            && let Some(cached) = guard.as_ref()
            && cached.expires_at_ms > now_ms + 30_000
        {
            return Ok(cached.clone());
        }

        if let Ok(Some(cached_json)) = get_cache::<String>(WEB_SESSION_CACHE_KEY.into())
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
        let now_secs = (Utc::now().timestamp().max(0)) as u64;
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

    async fn ensure_operation_hash(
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

    async fn pathfinder_query<V: Serialize>(
        &self,
        operation: &'static str,
        variables: &V,
    ) -> Result<Value, SpotApiError> {
        for attempt in 0..2 {
            let (session, hash) = self.ensure_operation_hash(operation).await?;
            let payload = PathfinderRequest {
                variables,
                operation_name: operation,
                extensions: PathfinderExtensions {
                    persisted_query: PersistedQuery {
                        version: 1,
                        sha256_hash: &hash,
                    },
                },
            };
            let res = self
                .http
                .post(PATHFINDER_URL)
                .header("User-Agent", CHROME_USER_AGENT)
                .header("Authorization", format!("Bearer {}", session.access_token))
                .header("client-token", &session.client_token)
                .header("Accept", "application/json")
                .json(&payload)
                .send()
                .await?;

            if res.status().as_u16() == 401 && attempt == 0 {
                self.clear_session();
                continue;
            }
            let body: Value = res.error_for_status()?.json().await?;
            return Ok(body);
        }
        Err(SpotApiError::Unauthorized)
    }

    async fn get_radio_playlist(&self, seed_uri: &str) -> Result<Option<String>, SpotApiError> {
        let cache_key = format!("spotapi:radio:{seed_uri}");
        if let Ok(Some(cached_uri)) = get_cache::<String>(&cache_key) {
            return Ok(Some(cached_uri));
        }

        for attempt in 0..2 {
            let session = self.ensure_session().await?;
            let url = format!("{SEED_TO_PLAYLIST_BASE_URL}{seed_uri}?response-format=json");
            let res = self
                .http
                .get(&url)
                .header("User-Agent", CHROME_USER_AGENT)
                .header("Authorization", format!("Bearer {}", session.access_token))
                .header("client-token", &session.client_token)
                .send()
                .await?;

            if res.status().as_u16() == 401 && attempt == 0 {
                self.clear_session();
                continue;
            }
            let body: RadioResponse = res.error_for_status()?.json().await?;

            let playlist_uri = body
                .media_items
                .into_iter()
                .find(|item| item.uri.starts_with("spotify:playlist:"))
                .map(|item| item.uri);
            if let Some(uri) = &playlist_uri {
                let _ = set_cache_with_ttl(&cache_key, uri, Some(3600));
            }
            return Ok(playlist_uri);
        }
        Ok(None)
    }

    async fn extend_playlist(
        &self,
        playlist_uri: &str,
        skip_track_ids: &[String],
        num_results: usize,
    ) -> Result<Vec<Song>, SpotApiError> {
        for attempt in 0..2 {
            let session = self.ensure_session().await?;
            let payload = ExtendPlaylistRequest {
                playlist_uri,
                track_skip_ids: skip_track_ids,
                num_results,
            };
            let res = self
                .http
                .post(EXTEND_PLAYLIST_URL)
                .header("User-Agent", CHROME_USER_AGENT)
                .header("Authorization", format!("Bearer {}", session.access_token))
                .header("client-token", &session.client_token)
                .header("Accept", "application/json")
                .json(&payload)
                .send()
                .await?;

            if res.status().as_u16() == 401 && attempt == 0 {
                self.clear_session();
                continue;
            }
            let body: ExtendPlaylistResponse = res.error_for_status()?.json().await?;

            return Ok(body
                .recommended_tracks
                .into_iter()
                .map(parse_extend_track)
                .collect());
        }
        Ok(Vec::new())
    }

    pub async fn search(&self, query: String) -> Result<SearchResult, SpotApiError> {
        let vars = SearchDesktopVariables {
            search_term: &query,
            offset: 0,
            limit: 20,
            number_of_top_results: 5,
            include_audiobooks: false,
            include_artist_has_concerts_field: false,
            include_pre_releases: false,
            include_album_pre_releases: false,
            include_authors: false,
            include_episode_content_ratings_v2: false,
        };
        let data = self.pathfinder_query("searchDesktop", &vars).await?;

        let root = &data["data"]["searchV2"];
        let mut songs = Vec::new();
        if let Some(items) = root["tracksV2"]["items"].as_array() {
            for item in items {
                if let Some(song) = parse_pathfinder_track(&item["item"]["data"]) {
                    songs.push(song);
                }
            }
        }
        let mut albums = Vec::new();
        if let Some(items) = root["albumsV2"]["items"].as_array() {
            for item in items {
                if let Some(album) = parse_pathfinder_album(&item["data"]) {
                    albums.push(album);
                }
            }
        }
        let mut artists = Vec::new();
        if let Some(items) = root["artists"]["items"].as_array() {
            for item in items {
                if let Some(artist) = parse_pathfinder_artist(&item["data"]) {
                    artists.push(artist);
                }
            }
        }
        let mut playlists = Vec::new();
        if let Some(items) = root["playlists"]["items"].as_array() {
            for item in items {
                if let Some(playlist) = parse_pathfinder_playlist(&item["data"]) {
                    playlists.push(playlist);
                }
            }
        }
        Ok(SearchResult {
            songs,
            albums,
            artists,
            playlists,
            ..Default::default()
        })
    }

    pub async fn song_from_id(&self, id: String) -> Result<Song, SpotApiError> {
        let raw_id = extract_spotify_raw_id(&id);
        let uri = format!("spotify:track:{raw_id}");
        let data = self
            .pathfinder_query("getTrack", &GetTrackVariables { uri: &uri })
            .await?;
        parse_pathfinder_track(&data["data"]["trackUnion"])
            .ok_or(SpotApiError::NotFound("track"))
    }

    pub async fn get_album_content(
        &self,
        album: Album,
        pagination: Pagination,
    ) -> Result<(Vec<Song>, Pagination), SpotApiError> {
        let raw_id = match album.album_id.as_deref() {
            Some(id) if !id.is_empty() => extract_spotify_raw_id(id),
            _ => {
                let name = album.album_name.unwrap_or_default();
                let searched = self.search(name).await?;
                let first = searched
                    .albums
                    .into_iter()
                    .next()
                    .and_then(|a| a.album_id)
                    .ok_or(SpotApiError::NotFound("album"))?;
                extract_spotify_raw_id(&first)
            }
        };
        let uri = format!("spotify:album:{raw_id}");
        let data = self
            .pathfinder_query(
                "getAlbum",
                &GetAlbumVariables {
                    uri: &uri,
                    locale: "",
                    offset: pagination.offset as u32,
                    limit: (pagination.limit as u32).min(50),
                },
            )
            .await?;

        let album_union = &data["data"]["albumUnion"];
        let album_meta = parse_pathfinder_album(album_union);
        let mut songs = Vec::new();
        if let Some(items) = album_union["tracksV2"]["items"].as_array() {
            for item in items {
                if let Some(mut song) = parse_pathfinder_track(&item["track"]) {
                    if song.album.is_none() {
                        song.album = album_meta.clone();
                    }
                    songs.push(song);
                }
            }
        }
        Ok((songs, pagination.next_page()))
    }

    pub async fn get_playlist_content(
        &self,
        playlist: Playlist,
        pagination: Pagination,
    ) -> Result<(Vec<Song>, Pagination), SpotApiError> {
        let raw_id = playlist
            .playlist_id
            .as_deref()
            .map(extract_spotify_raw_id)
            .filter(|id| !id.is_empty())
            .ok_or(SpotApiError::NotFound("playlist_id"))?;
        let uri = format!("spotify:playlist:{raw_id}");
        let data = self
            .pathfinder_query(
                "fetchPlaylistContents",
                &FetchPlaylistVariables {
                    uri: &uri,
                    offset: pagination.offset as u32,
                    limit: (pagination.limit as u32).min(100),
                    enable_watch_feed_entrypoint: false,
                    include_episode_content_ratings_v2: true,
                },
            )
            .await?;

        let mut songs = Vec::new();
        if let Some(items) = data["data"]["playlistV2"]["content"]["items"].as_array() {
            for item in items {
                if let Some(song) = parse_pathfinder_track(&item["itemV2"]["data"]) {
                    songs.push(song);
                }
            }
        }
        Ok((songs, pagination.next_page()))
    }

    pub async fn get_artist_content(
        &self,
        artist: Artist,
        pagination: Pagination,
    ) -> Result<(Vec<Song>, Pagination), SpotApiError> {
        let raw_id = match artist.artist_id.as_deref() {
            Some(id) if !id.is_empty() => extract_spotify_raw_id(id),
            _ => {
                let name = artist.artist_name.unwrap_or_default();
                let searched = self.search(name).await?;
                let first = searched
                    .artists
                    .into_iter()
                    .next()
                    .and_then(|a| a.artist_id)
                    .ok_or(SpotApiError::NotFound("artist"))?;
                extract_spotify_raw_id(&first)
            }
        };
        let uri = format!("spotify:artist:{raw_id}");
        let data = self
            .pathfinder_query(
                "queryArtistOverview",
                &ArtistOverviewVariables {
                    uri: &uri,
                    locale: "",
                },
            )
            .await?;

        let mut songs = Vec::new();
        if let Some(items) =
            data["data"]["artistUnion"]["discography"]["topTracks"]["items"].as_array()
        {
            for item in items {
                if let Some(song) = parse_pathfinder_track(&item["track"]) {
                    songs.push(song);
                }
            }
        }
        Ok((songs, pagination.next_page()))
    }

    pub async fn get_recommendations_for_songs(
        &self,
        related_songs: &[Song],
    ) -> Result<Vec<Song>, SpotApiError> {
        if related_songs.is_empty() {
            return Ok(Vec::new());
        }

        self.ensure_session().await?;

        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        for song in related_songs {
            if let Some(id) = song.song.as_ref().and_then(|s| s.id.as_deref()) {
                let raw = extract_spotify_raw_id(id);
                if !raw.is_empty() {
                    seen_ids.insert(raw);
                }
            }
            let title = song.song.as_ref().and_then(|s| s.title.as_deref());
            let artist = song.artists.first().and_then(|a| a.artist_name.as_deref());
            let key = format_song_identity_key(title, artist);
            if key != "|" {
                seen_keys.insert(key);
            }
        }
        let skip_track_ids: Vec<String> = seen_ids.iter().take(50).cloned().collect();

        let mut seed_uris: Vec<String> = Vec::new();
        let step = (related_songs.len() / 5).max(1);
        for song in related_songs.iter().step_by(step) {
            if seed_uris.len() >= 3 {
                break;
            }
            if let Some(raw_id) = song
                .song
                .as_ref()
                .and_then(|s| s.id.as_deref())
                .filter(|id| {
                    id.starts_with("app.moosync.spotify:")
                        || id.starts_with("spotify:track:")
                        || id.starts_with("spotify:")
                })
                .map(extract_spotify_raw_id)
                .filter(|id| !id.is_empty())
            {
                let uri = format!("spotify:track:{raw_id}");
                if !seed_uris.contains(&uri) {
                    seed_uris.push(uri);
                }
            } else if let Some(aid) = song
                .artists
                .first()
                .and_then(|a| a.artist_id.as_deref())
                .map(extract_spotify_raw_id)
                .filter(|id| !id.is_empty())
            {
                let uri = format!("spotify:artist:{aid}");
                if !seed_uris.contains(&uri) {
                    seed_uris.push(uri);
                }
            }
        }

        if seed_uris.is_empty() {
            return Ok(Vec::new());
        }

        let mut results = Vec::new();
        for seed_uri in seed_uris {
            if results.len() >= 30 {
                break;
            }
            match self.get_radio_playlist(&seed_uri).await {
                Ok(Some(playlist_uri)) => {
                    info!("SpotApi resolved radio playlist {playlist_uri} for {seed_uri}");
                    match self.extend_playlist(&playlist_uri, &skip_track_ids, 20).await {
                        Ok(tracks) => {
                            for song in tracks {
                                let raw_id = song
                                    .song
                                    .as_ref()
                                    .and_then(|s| s.id.as_deref())
                                    .map(extract_spotify_raw_id)
                                    .unwrap_or_default();
                                let title = song.song.as_ref().and_then(|s| s.title.as_deref());
                                let artist =
                                    song.artists.first().and_then(|a| a.artist_name.as_deref());
                                let key = format_song_identity_key(title, artist);
                                if accept_unique_recommendation(
                                    &raw_id,
                                    &key,
                                    &mut seen_ids,
                                    &mut seen_keys,
                                    results.len(),
                                    30,
                                ) {
                                    results.push(song);
                                }
                            }
                        }
                        Err(e) => warn!("SpotApi extendp failed for {playlist_uri}: {e}"),
                    }
                }
                Ok(None) => info!("SpotApi found no radio playlist for {seed_uri}"),
                Err(e) => warn!("SpotApi radio failed for {seed_uri}: {e}"),
            }
        }
        Ok(results)
    }
}

fn parse_extend_track(track: ExtendTrack) -> Song {
    let uri = track
        .original_id
        .unwrap_or_else(|| format!("spotify:track:{}", track.id));
    let cover = track
        .album
        .as_ref()
        .and_then(|a| a.large_image_url.clone().or_else(|| a.image_url.clone()));
    let album = track.album.map(|a| Album {
        album_id: a.id,
        album_name: a.name,
        album_coverpath_high: a.large_image_url.or_else(|| a.image_url.clone()),
        album_coverpath_low: a.image_url,
        ..Default::default()
    });
    let artists = track
        .artists
        .into_iter()
        .map(|a| Artist {
            artist_id: a.id,
            artist_name: Some(a.name),
            ..Default::default()
        })
        .collect();
    let duration = track
        .duration
        .map(|ms| moosync_edk::api::duration_to_proto(std::time::Duration::from_millis(ms)));

    Song {
        song: Some(InnerSong {
            id: Some(uri.clone()),
            title: Some(track.name),
            duration,
            r#type: SongType::Spotify as i32,
            url: Some(uri.clone()),
            song_cover_path_high: cover,
            playback_url: Some(PlaybackUrl {
                url: uri,
                ..Default::default()
            }),
            ..Default::default()
        }),
        album,
        artists,
        ..Default::default()
    }
}

fn first_cover_url(val: &Value) -> Option<String> {
    val["sources"]
        .as_array()
        .and_then(|arr| arr.last().or_else(|| arr.first()))
        .and_then(|item| item["url"].as_str())
        .map(ToString::to_string)
}

fn parse_pathfinder_track(val: &Value) -> Option<Song> {
    let name = val["name"].as_str()?.to_string();
    let uri = val["uri"]
        .as_str()
        .map(ToString::to_string)
        .or_else(|| val["id"].as_str().map(|id| format!("spotify:track:{id}")))?;
    let duration_ms = val["duration"]["totalMilliseconds"]
        .as_u64()
        .or_else(|| val["trackDuration"]["totalMilliseconds"].as_u64())
        .unwrap_or(0);
    let cover = first_cover_url(&val["albumOfTrack"]["coverArt"]);
    let album = parse_pathfinder_album(&val["albumOfTrack"]);
    let artists = val["artists"]["items"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let artist_name = a["profile"]["name"].as_str()?.to_string();
                    let artist_id = a["uri"].as_str().map(ToString::to_string);
                    Some(Artist {
                        artist_id,
                        artist_name: Some(artist_name),
                        ..Default::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Some(Song {
        song: Some(InnerSong {
            id: Some(uri.clone()),
            title: Some(name),
            duration: Some(moosync_edk::api::duration_to_proto(
                std::time::Duration::from_millis(duration_ms),
            )),
            r#type: SongType::Spotify as i32,
            url: Some(uri.clone()),
            song_cover_path_high: cover,
            playback_url: Some(PlaybackUrl {
                url: uri,
                ..Default::default()
            }),
            ..Default::default()
        }),
        album,
        artists,
        ..Default::default()
    })
}

fn parse_pathfinder_album(val: &Value) -> Option<Album> {
    let album_name = val["name"].as_str().map(ToString::to_string);
    let album_id = val["uri"].as_str().map(ToString::to_string);
    if album_name.is_none() && album_id.is_none() {
        return None;
    }
    let cover = first_cover_url(&val["coverArt"]);
    Some(Album {
        album_id,
        album_name,
        album_coverpath_high: cover.clone(),
        album_coverpath_low: cover,
        ..Default::default()
    })
}

fn parse_pathfinder_artist(val: &Value) -> Option<Artist> {
    let artist_name = val["profile"]["name"].as_str()?.to_string();
    let artist_id = val["uri"].as_str().map(ToString::to_string);
    let cover = first_cover_url(&val["visuals"]["avatarImage"]);
    Some(Artist {
        artist_id,
        artist_name: Some(artist_name),
        artist_coverpath: cover,
        ..Default::default()
    })
}

fn parse_pathfinder_playlist(val: &Value) -> Option<Playlist> {
    let playlist_name = val["name"].as_str()?.to_string();
    let playlist_id = val["uri"].as_str().map(ToString::to_string);
    let cover = first_cover_url(&val["images"]["items"][0]);
    Some(Playlist {
        playlist_id,
        playlist_name,
        playlist_coverpath: cover,
        ..Default::default()
    })
}
