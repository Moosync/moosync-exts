pub mod helpers;
mod models;
mod parser;
mod session;

use std::sync::Mutex;

use moosync_edk::{
    cache::{get_cache, set_cache_with_ttl},
    info,
    types::{Album, Artist, Playlist, SearchResult, Song},
    warn,
};
use reqwest::{Client, Response};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::errors::SpotApiError;
use crate::pagination::Pagination;
use crate::recommendations::{
    RecommendationCollector, RecommendationOptions, artist_name_matches, collect_skip_track_ids,
    extract_direct_seed_uri, extract_known_spotify_id, extract_spotify_raw_id,
    sample_diverse_seeds,
};

use models::{
    ArtistOverviewVariables, ExtendPlaylistRequest, ExtendPlaylistResponse, FetchPlaylistVariables,
    GetAlbumVariables, GetTrackVariables, PathfinderExtensions, PathfinderRequest, PersistedQuery,
    RadioResponse, SearchDesktopVariables,
};
use parser::{
    parse_extend_track, parse_pathfinder_album, parse_pathfinder_artist, parse_pathfinder_playlist,
    parse_pathfinder_track,
};
use session::{CHROME_USER_AGENT, WebPlayerSession};

const PATHFINDER_URL: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
const EXTEND_PLAYLIST_URL: &str = "https://spclient.wg.spotify.com/playlistextender/extendp/";
const SEED_TO_PLAYLIST_BASE_URL: &str =
    "https://spclient.wg.spotify.com/inspiredby-mix/v2/seed_to_playlist/";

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

    async fn send_authed_with_retry<T, F, Fut>(&self, send: F) -> Result<T, SpotApiError>
    where
        T: DeserializeOwned,
        F: Fn(WebPlayerSession) -> Fut,
        Fut: std::future::Future<Output = Result<Response, SpotApiError>>,
    {
        for attempt in 0..2 {
            let session = self.ensure_session().await?;
            let response = send(session).await?;
            if response.status().as_u16() == 401 && attempt == 0 {
                self.clear_session();
                continue;
            }
            let body: T = response.error_for_status()?.json().await?;
            return Ok(body);
        }
        Err(SpotApiError::Unauthorized)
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
            let response = self
                .http
                .post(PATHFINDER_URL)
                .header("User-Agent", CHROME_USER_AGENT)
                .header("Authorization", format!("Bearer {}", session.access_token))
                .header("client-token", &session.client_token)
                .header("Accept", "application/json")
                .json(&payload)
                .send()
                .await?;

            if response.status().as_u16() == 401 && attempt == 0 {
                self.clear_session();
                continue;
            }
            let body: Value = response.error_for_status()?.json().await?;
            return Ok(body);
        }
        Err(SpotApiError::Unauthorized)
    }

    async fn get_radio_playlist(&self, seed_uri: &str) -> Result<Option<String>, SpotApiError> {
        let cache_key = format!("spotapi:radio:{seed_uri}");
        if let Ok(Some(cached_uri)) = get_cache::<String>(&cache_key) {
            return Ok(Some(cached_uri));
        }

        let url = format!("{SEED_TO_PLAYLIST_BASE_URL}{seed_uri}?response-format=json");
        let body: RadioResponse = self
            .send_authed_with_retry(|session| {
                let req = self
                    .http
                    .get(&url)
                    .header("User-Agent", CHROME_USER_AGENT)
                    .header("Authorization", format!("Bearer {}", session.access_token))
                    .header("client-token", &session.client_token);
                async move { Ok(req.send().await?) }
            })
            .await?;

        let playlist_uri = body
            .media_items
            .into_iter()
            .find(|item| item.uri.starts_with("spotify:playlist:"))
            .map(|item| item.uri);
        if let Some(uri) = &playlist_uri {
            let _ = set_cache_with_ttl(&cache_key, uri, Some(3600));
        }
        Ok(playlist_uri)
    }

    async fn extend_playlist(
        &self,
        playlist_uri: &str,
        skip_track_ids: &[String],
        num_results: usize,
    ) -> Result<Vec<Song>, SpotApiError> {
        let payload = ExtendPlaylistRequest {
            playlist_uri,
            track_skip_ids: skip_track_ids,
            num_results,
        };
        let body: ExtendPlaylistResponse = self
            .send_authed_with_retry(|session| {
                let req = self
                    .http
                    .post(EXTEND_PLAYLIST_URL)
                    .header("User-Agent", CHROME_USER_AGENT)
                    .header("Authorization", format!("Bearer {}", session.access_token))
                    .header("client-token", &session.client_token)
                    .header("Accept", "application/json")
                    .json(&payload);
                async move { Ok(req.send().await?) }
            })
            .await?;

        Ok(body
            .recommended_tracks
            .into_iter()
            .map(parse_extend_track)
            .collect())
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

        let songs = root["tracksV2"]["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| parse_pathfinder_track(&item["item"]["data"]))
                    .collect()
            })
            .unwrap_or_default();
        let albums = root["albumsV2"]["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| parse_pathfinder_album(&item["data"]))
                    .collect()
            })
            .unwrap_or_default();
        let artists = root["artists"]["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| parse_pathfinder_artist(&item["data"]))
                    .collect()
            })
            .unwrap_or_default();
        let playlists = root["playlists"]["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| parse_pathfinder_playlist(&item["data"]))
                    .collect()
            })
            .unwrap_or_default();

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
        parse_pathfinder_track(&data["data"]["trackUnion"]).ok_or(SpotApiError::NotFound("track"))
    }

    pub async fn album_from_id(&self, id: String) -> Result<Album, SpotApiError> {
        let raw_id = extract_spotify_raw_id(&id);
        let uri = format!("spotify:album:{raw_id}");
        let data = self
            .pathfinder_query(
                "getAlbum",
                &GetAlbumVariables {
                    uri: &uri,
                    locale: "",
                    offset: 0,
                    limit: 1,
                },
            )
            .await?;
        parse_pathfinder_album(&data["data"]["albumUnion"]).ok_or(SpotApiError::NotFound("album"))
    }

    pub async fn artist_from_id(&self, id: String) -> Result<Artist, SpotApiError> {
        let raw_id = extract_spotify_raw_id(&id);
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
        parse_pathfinder_artist(&data["data"]["artistUnion"]).ok_or(SpotApiError::NotFound("artist"))
    }

    pub async fn playlist_from_id(&self, id: String) -> Result<Playlist, SpotApiError> {
        let raw_id = extract_spotify_raw_id(&id);
        let uri = format!("spotify:playlist:{raw_id}");
        let data = self
            .pathfinder_query(
                "fetchPlaylistContents",
                &FetchPlaylistVariables {
                    uri: &uri,
                    offset: 0,
                    limit: 1,
                    enable_watch_feed_entrypoint: false,
                    include_episode_content_ratings_v2: true,
                },
            )
            .await?;
        parse_pathfinder_playlist(&data["data"]["playlistV2"])
            .ok_or(SpotApiError::NotFound("playlist"))
    }

    pub async fn resolve_short_link(&self, url: &str) -> Result<String, SpotApiError> {
        let resp = self
            .http
            .get(url)
            .header("User-Agent", CHROME_USER_AGENT)
            .send()
            .await?;
        Ok(resp.url().to_string())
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
                    offset: pagination.offset,
                    limit: pagination.limit.min(50),
                },
            )
            .await?;

        let album_union = &data["data"]["albumUnion"];
        let album_meta = parse_pathfinder_album(album_union);
        let songs = album_union["tracksV2"]["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let mut song = parse_pathfinder_track(&item["track"])?;
                        if song.album.is_none() {
                            song.album = album_meta.clone();
                        }
                        Some(song)
                    })
                    .collect()
            })
            .unwrap_or_default();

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
                    offset: pagination.offset,
                    limit: pagination.limit.min(100),
                    enable_watch_feed_entrypoint: false,
                    include_episode_content_ratings_v2: true,
                },
            )
            .await?;

        let songs = data["data"]["playlistV2"]["content"]["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| parse_pathfinder_track(&item["itemV2"]["data"]))
                    .collect()
            })
            .unwrap_or_default();

        Ok((songs, pagination.next_page()))
    }

    pub async fn get_artist_content(
        &self,
        artist: Artist,
        pagination: Pagination,
    ) -> Result<(Vec<Song>, Pagination), SpotApiError> {
        let raw_id = match artist.artist_id.as_deref().and_then(extract_known_spotify_id) {
            Some(id) => id,
            None => {
                let name = artist
                    .artist_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .ok_or(SpotApiError::NotFound("artist"))?;
                let searched = self.search(name.to_string()).await?;
                let matched = searched
                    .artists
                    .into_iter()
                    .find(|a| {
                        a.artist_name
                            .as_deref()
                            .is_some_and(|candidate| artist_name_matches(candidate, name))
                    })
                    .and_then(|a| a.artist_id)
                    .ok_or(SpotApiError::NotFound("artist"))?;
                extract_spotify_raw_id(&matched)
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

        let songs = data["data"]["artistUnion"]["discography"]["topTracks"]["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| parse_pathfinder_track(&item["track"]))
                    .filter(|song| {
                        song.artists.is_empty()
                            || song.artists.iter().any(|a| {
                                a.artist_id
                                    .as_deref()
                                    .map(extract_spotify_raw_id)
                                    .as_deref()
                                    == Some(raw_id.as_str())
                            })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok((songs, pagination.next_page()))
    }

    /// Generates Spotify radio recommendations for `related_songs`, respecting exclusions and limit.
    pub async fn get_recommendations_for_songs(
        &self,
        related_songs: &[Song],
        opts: &RecommendationOptions<'_>,
    ) -> Result<Vec<Song>, SpotApiError> {
        if related_songs.is_empty() {
            return Ok(Vec::new());
        }

        self.ensure_session().await?;

        let mut collector = RecommendationCollector::from_request(related_songs, opts);
        let related_ids: Vec<String> = related_songs
            .iter()
            .filter_map(|song| song.song.as_ref().and_then(|s| s.id.clone()))
            .collect();
        let skip_track_ids = collect_skip_track_ids(opts.exclude_song_ids, &related_ids, 50);
        let seed_uris = self.resolve_seed_uris(related_songs).await;
        if seed_uris.is_empty() {
            return Ok(Vec::new());
        }

        let per_seed_results = opts.limit.min(20);
        for seed_uri in seed_uris {
            if collector.is_full() {
                break;
            }
            match self.get_radio_playlist(&seed_uri).await {
                Ok(Some(playlist_uri)) => {
                    info!("SpotApi resolved radio playlist {playlist_uri} for {seed_uri}");
                    match self
                        .extend_playlist(&playlist_uri, &skip_track_ids, per_seed_results)
                        .await
                    {
                        Ok(tracks) => {
                            for song in tracks {
                                collector.push_unique(song);
                            }
                        }
                        Err(e) => warn!("SpotApi extendp failed for {playlist_uri}: {e}"),
                    }
                }
                Ok(None) => info!("SpotApi found no radio playlist for {seed_uri}"),
                Err(e) => warn!("SpotApi radio failed for {seed_uri}: {e}"),
            }
        }
        Ok(collector.into_songs())
    }

    /// Resolves up to 3 validated Spotify seed URIs, searching Spotify for non-Spotify seeds.
    async fn resolve_seed_uris(&self, related_songs: &[Song]) -> Vec<String> {
        let mut seed_uris = Vec::new();
        for song in sample_diverse_seeds(related_songs, 5) {
            if seed_uris.len() >= 3 {
                break;
            }
            let song_id = song.song.as_ref().and_then(|s| s.id.as_deref());
            let artist_id = song.artists.first().and_then(|a| a.artist_id.as_deref());
            let uri = match extract_direct_seed_uri(song_id, artist_id) {
                Some(direct) => Some(direct),
                None => self.search_seed_uri(song).await,
            };
            if let Some(uri) = uri
                && !seed_uris.contains(&uri)
            {
                seed_uris.push(uri);
            }
        }
        seed_uris
    }

    /// Resolves a non-Spotify seed song to a validated Spotify track or artist URI via search.
    async fn search_seed_uri(&self, song: &Song) -> Option<String> {
        let title = song
            .song
            .as_ref()
            .and_then(|s| s.title.as_deref())
            .map(str::trim)
            .unwrap_or("");
        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .map(str::trim)
            .unwrap_or("");
        let query = if !artist.is_empty() && !title.is_empty() && !title.eq_ignore_ascii_case(artist)
        {
            format!("{artist} {title}")
        } else if !title.is_empty() {
            title.to_string()
        } else {
            artist.to_string()
        };
        if query.is_empty() {
            return None;
        }
        let search_res = match self.search(query).await {
            Ok(res) => res,
            Err(e) => {
                warn!("SpotApi seed search failed: {e}");
                return None;
            }
        };
        if let Some(track_id) = search_res
            .songs
            .iter()
            .filter_map(|s| s.song.as_ref().and_then(|inner| inner.id.as_deref()))
            .find_map(extract_known_spotify_id)
        {
            return Some(format!("spotify:track:{track_id}"));
        }
        search_res
            .artists
            .iter()
            .filter_map(|a| a.artist_id.as_deref())
            .find_map(extract_known_spotify_id)
            .map(|artist_id| format!("spotify:artist:{artist_id}"))
    }
}
