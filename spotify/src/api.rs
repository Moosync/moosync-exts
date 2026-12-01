use std::collections::HashSet;

use chrono::{DateTime, TimeDelta, Utc};
use futures::StreamExt;
use moosync_edk::info;
use oauth2::{
    AuthUrl, AuthorizationCode, Client, ClientId, ClientSecret, CsrfToken, EmptyExtraTokenFields,
    EndpointNotSet, EndpointSet, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl,
    RevocationErrorResponseType, Scope, StandardErrorResponse, StandardRevocableToken,
    StandardTokenIntrospectionResponse, StandardTokenResponse, TokenResponse, TokenUrl,
    basic::{BasicClient, BasicErrorResponseType, BasicTokenType},
};
use rspotify::{
    AuthCodePkceSpotify, Token,
    clients::OAuthClient,
    model::{
        AlbumId, ArtistId, Market, PlaylistId, SearchType,
        SimplifiedArtist, SubscriptionLevel, TrackId,
    },
    prelude::BaseClient,
};
use serde::{Deserialize, Serialize};
use url::Url;

use moosync_edk::types::{
    Album, Artist, Playlist, SearchResult, Song,
};

use crate::errors::OfficialApiError;
use crate::utils::{self, Pagination};

pub type OfficialApiResult<T> = Result<T, OfficialApiError>;

pub type OAuth2Client = Client<
    StandardErrorResponse<BasicErrorResponseType>,
    StandardTokenResponse<EmptyExtraTokenFields, BasicTokenType>,
    StandardTokenIntrospectionResponse<EmptyExtraTokenFields, BasicTokenType>,
    StandardRevocableToken,
    StandardErrorResponse<RevocationErrorResponseType>,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
>;

#[derive(Debug, Clone, Default)]
pub(crate) struct SpotifyConfig {
    pub(crate) client_secret: String,
    pub(crate) client_id: String,
    pub(crate) redirect_uri: &'static str,
    pub(crate) scopes: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenHolder {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
    pub expires_at: i64,
    pub scope: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ApiClient {
    api_client: AuthCodePkceSpotify,
    config: SpotifyConfig,
    verifier: Option<(OAuth2Client, PkceCodeVerifier, CsrfToken)>,
    tokens: Option<TokenHolder>,
    is_premium: bool,
}

impl ApiClient {
    pub fn new(config: SpotifyConfig) -> Self {
        Self {
            config,
            ..Default::default()
        }
    }

    pub async fn set_tokens(&mut self, tokens: Option<TokenHolder>) {
        self.tokens = tokens.clone();
        self.api_client.creds =
            rspotify::Credentials::new(&self.config.client_id, &self.config.client_secret);
        self.api_client.config.token_refreshing = true;
        if let Some(token_holder) = tokens {
            let mut api_client_tokens = self.api_client.token.lock().await.unwrap();
            let expires_at_dt = DateTime::<Utc>::from_timestamp_millis(token_holder.expires_at)
                .ok_or("Invalid timestamp")
                .unwrap();
            *api_client_tokens = Some(Token {
                access_token: token_holder.access_token,
                expires_in: TimeDelta::seconds(token_holder.expires_in as i64),
                expires_at: Some(expires_at_dt),
                refresh_token: Some(token_holder.refresh_token),
                scopes: HashSet::from_iter(self.config.scopes.iter().map(|v| v.to_string())),
            });
        }
    }

    pub fn get_tokens(&self) -> Option<TokenHolder> {
        self.tokens.clone()
    }

    fn get_oauth_client(&self) -> OAuth2Client {
        let auth_url = AuthUrl::new("https://accounts.spotify.com/authorize".to_string())
            .expect("Invalid auth URL");
        let token_url = TokenUrl::new("https://accounts.spotify.com/api/token".to_string())
            .expect("Invalid token URL");

        let mut client = BasicClient::new(ClientId::new(self.config.client_id.clone()))
            .set_auth_uri(auth_url)
            .set_token_uri(token_url)
            .set_redirect_uri(
                RedirectUrl::new(self.config.redirect_uri.to_string())
                    .expect("Invalid redirect URI"),
            );

        if !self.config.client_secret.is_empty() {
            client = client.set_client_secret(ClientSecret::new(self.config.client_secret.clone()));
        };

        client
    }

    pub fn login(&mut self) -> OfficialApiResult<String> {
        let client = self.get_oauth_client();
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();

        let builder = client
            .authorize_url(CsrfToken::new_random)
            .add_scopes(self.config.scopes.iter().map(|s| Scope::new(s.to_string())))
            .set_pkce_challenge(pkce_challenge);

        let (auth_url, csrf_token) = builder.url();

        self.verifier = Some((client, pkce_verifier, csrf_token));

        Ok(auth_url.to_string())
    }

    pub fn logout(&mut self) {
        self.tokens = None;
        self.verifier = None;
        self.api_client = AuthCodePkceSpotify::default();
    }

    pub async fn authorize(&mut self, code: String) -> OfficialApiResult<()> {
        let code_val = if code.contains("?") || code.contains("code=") || code.contains("&") || code.starts_with("http") || code.starts_with("moosync://") {
            let url_str = if !code.starts_with("http") && !code.starts_with("moosync://") {
                if code.starts_with("?") {
                    format!("https://moosync.app/{}", code)
                } else if code.contains("code=") {
                    format!("https://moosync.app/?{}", code)
                } else {
                    format!("https://moosync.app/?code={}", code)
                }
            } else {
                code
            };
            let url = Url::parse(&url_str).map_err(|e| e.to_string())?;
            url.query_pairs()
                .find(|(k, _)| k == "code")
                .map(|(_, v)| v.to_string())
                .ok_or("Code not found in URL")?
        } else {
            code
        };

        info!("Got code {}", code_val);

        let (client, verifier) = match self.verifier.as_ref() {
            Some((c, v, _)) => (c.clone(), Some(PkceCodeVerifier::new(v.secret().clone()))),
            None => (self.get_oauth_client(), None),
        };

        let http_client = reqwest::ClientBuilder::new()
            .build()
            .map_err(|e| e.to_string())?;

        let mut req_builder = client.exchange_code(AuthorizationCode::new(code_val));
        if let Some(verifier) = verifier {
            req_builder = req_builder.set_pkce_verifier(verifier);
        }

        let res = req_builder
            .request_async(&http_client)
            .await
            .map_err(|e| format!("Token exchange failed: {}", e))?;

        self.verifier = None;

        let refresh_token = res
            .refresh_token()
            .map(|r| r.secret().clone())
            .unwrap_or_default();

        let expires_in_sec = res.expires_in().map(|d| d.as_secs()).unwrap_or(3600);

        let now_sec = moosync_edk::api::system_time(moosync_edk::types::SystemTimeRequest {})
            .map(|r| r.timestamp)
            .unwrap_or(0);

        let expires_at_ms = (now_sec + expires_in_sec) * 1000;

        let token_holder = TokenHolder {
            access_token: res.access_token().secret().clone(),
            refresh_token: refresh_token.clone(),
            expires_in: expires_in_sec,
            expires_at: expires_at_ms as i64,
            scope: None,
        };

        self.tokens = Some(token_holder.clone());
        info!("Got tokens {:?}", self.tokens);

        let expires_at_dt = DateTime::<Utc>::from_timestamp_millis(token_holder.expires_at)
            .ok_or("Invalid timestamp")?;

        self.api_client = AuthCodePkceSpotify::from_token(Token {
            access_token: token_holder.access_token,
            expires_in: TimeDelta::seconds(token_holder.expires_in as i64),
            expires_at: Some(expires_at_dt),
            refresh_token: Some(token_holder.refresh_token),
            scopes: HashSet::from_iter(self.config.scopes.iter().map(|v| v.to_string())),
        });
        self.api_client.config.token_refreshing = true;

        Ok(())
    }

    pub async fn get_username(&mut self) -> OfficialApiResult<Option<String>> {
        info!("Fetching user details for spotify");
        let user = match self.api_client.current_user().await {
            Ok(u) => u,
            Err(e) => {
                moosync_edk::error!("Failed to fetch current_user: {:?}", e);
                return Err(OfficialApiError::Client(e.to_string()));
            }
        };
        info!("Got user {:?}", user);
        if let Some(subscription) = user.product {
            if subscription == SubscriptionLevel::Premium {
                self.is_premium = true
            }
        }

        Ok(user.display_name)
    }

    pub fn is_premium(&self) -> bool {
        self.is_premium
    }

    pub fn match_id(&self, id: String) -> bool {
        id.starts_with("app.moosync.spotify:")
    }

    pub async fn fetch_user_playlists(
        &self,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Playlist>, Pagination)> {
        let mut ret = vec![];
        let playlists = self
            .api_client
            .current_user_playlists_manual(Some(pagination.limit), Some(pagination.offset))
            .await
            .map_err(|e| format!("Failed to fetch playlists: {}", e))?;

        for playlist in playlists.items {
            ret.push(utils::parse_playlist(playlist));
        }

        Ok((ret, pagination.next_page()))
    }

    pub async fn get_playlist_content(
        &self,
        playlist: Playlist,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Song>, Pagination)> {
        let mut ret = vec![];
        let playlist_id_str = playlist.playlist_id.ok_or("Playlist ID cannot be none")?;

        let playlist_id = playlist_id_str
            .strip_prefix("app.moosync.spotify:")
            .unwrap_or(&playlist_id_str);

        let items = self
            .api_client
            .playlist_items_manual(
                PlaylistId::from_id_or_uri(playlist_id).map_err(|e| e.to_string())?,
                None,
                None,
                Some(pagination.limit),
                Some(pagination.offset),
            )
            .await
            .map_err(|e| format!("Failed to fetch playlist items: {}", e))?;

        for i in items.items {
            if i.is_local {
                continue;
            }

            match i.track {
                Some(rspotify::model::PlayableItem::Track(t)) => {
                    ret.push(utils::parse_track(t));
                }
                _ => continue,
            }
        }
        Ok((ret, pagination.next_page()))
    }

    pub async fn search(&self, term: String) -> OfficialApiResult<SearchResult> {
        let mut ret = SearchResult {
            songs: vec![],
            albums: vec![],
            artists: vec![],
            playlists: vec![],
            ..Default::default()
        };

        // Helper macro to reduce repetition, similar to the original implementation
        macro_rules! search_and_parse {
            ($type:expr, $variant:path, $parse_fn:expr, $result_vec:expr) => {
                if let Ok($variant(items)) = self
                    .api_client
                    .search(&term, $type, None, None, Some(50), Some(0))
                    .await
                {
                    for item in items.items {
                        $parse_fn(item, &mut $result_vec);
                    }
                }
            };
        }

        search_and_parse!(
            SearchType::Track,
            rspotify::model::SearchResult::Tracks,
            |item, vec: &mut Vec<Song>| vec.push(utils::parse_track(item)),
            ret.songs
        );

        search_and_parse!(
            SearchType::Playlist,
            rspotify::model::SearchResult::Playlists,
            |item, vec: &mut Vec<Playlist>| vec.push(utils::parse_playlist(item)),
            ret.playlists
        );

        search_and_parse!(
            SearchType::Artist,
            rspotify::model::SearchResult::Artists,
            |item: rspotify::model::FullArtist, vec: &mut Vec<Artist>| vec.push(
                utils::parse_artist(
                    SimplifiedArtist {
                        external_urls: item.external_urls,
                        href: Some(item.href),
                        id: Some(item.id),
                        name: item.name,
                    },
                    Some(item.images)
                )
            ),
            ret.artists
        );

        search_and_parse!(
            SearchType::Album,
            rspotify::model::SearchResult::Albums,
            |item, vec: &mut Vec<Album>| vec.push(utils::parse_album(item)),
            ret.albums
        );

        Ok(ret)
    }

    pub async fn song_from_url(&self, url: String) -> OfficialApiResult<Song> {
        let track_id_str = Url::parse(&url)
            .map(|u| {
                let path = u.path().to_string();
                if path.starts_with("track:") {
                    url.clone()
                } else {
                    path
                }
            })
            .unwrap_or_else(|_| url.clone());

        let track = self
            .api_client
            .track(
                TrackId::from_id_or_uri(&track_id_str).map_err(|e| e.to_string())?,
                None,
            )
            .await
            .map_err(|e| format!("Failed to fetch track from URL: {}", e))?;

        Ok(utils::parse_track(track))
    }

    pub async fn song_from_id(&self, id: String) -> OfficialApiResult<Song> {
        let stripped_id = id
            .strip_prefix("app.moosync.spotify:")
            .or_else(|| id.strip_prefix("spotify:track:"))
            .or_else(|| id.strip_prefix("spotify:"))
            .unwrap_or(&id);
        self.song_from_url(stripped_id.trim().to_string()).await
    }

    pub async fn get_suggestions(&self) -> OfficialApiResult<Vec<Song>> {
        let mut songs = Vec::new();
        let mut top_tracks = self.api_client.current_user_top_tracks(None);

        while songs.len() < 20 {
            match top_tracks.next().await {
                Some(Ok(track)) => songs.push(utils::parse_track(track)),
                Some(Err(e)) => {
                    moosync_edk::warn!("get_suggestions top_tracks error: {e}");
                    break;
                }
                None => break,
            }
        }

        Ok(songs)
    }

    pub async fn get_recommendations_for_songs(
        &self,
        related_songs: &[Song],
    ) -> OfficialApiResult<Vec<Song>> {
        if related_songs.is_empty() {
            return self.get_suggestions().await;
        }

        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        for song in related_songs {
            if let Some(id) = song.song.as_ref().and_then(|s| s.id.as_deref()) {
                let raw = extract_spotify_raw_id(id);
                if !raw.is_empty() {
                    seen_ids.insert(raw);
                }
            }
            let key = song_identity_key(song);
            if key != "|" {
                seen_keys.insert(key);
            }
        }

        // Sample up to 5 diverse seed songs across the listen history
        let mut seeds: Vec<&Song> = Vec::new();
        let mut seen_seed_artists = HashSet::new();
        let step = (related_songs.len() / 5).max(1);
        for song in related_songs.iter().step_by(step) {
            if seeds.len() >= 5 {
                break;
            }
            let artist_name = song
                .artists
                .first()
                .and_then(|a| a.artist_name.as_deref())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if artist_name.is_empty() || seen_seed_artists.insert(artist_name) {
                seeds.push(song);
            }
        }
        for song in related_songs {
            if seeds.len() >= 5 {
                break;
            }
            if !seeds
                .iter()
                .any(|s| std::ptr::eq(*s, song))
            {
                seeds.push(song);
            }
        }

        let mut seed_artist_ids: Vec<ArtistId<'static>> = Vec::new();
        let mut seed_artist_names: Vec<String> = Vec::new();

        for song in &seeds {
            let mut has_artist_id = false;
            let mut has_artist_name = false;
            if let Some(artist) = song.artists.first() {
                if let Some(name) = artist.artist_name.as_deref() {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        has_artist_name = true;
                        if !seed_artist_names
                            .iter()
                            .any(|n| n.eq_ignore_ascii_case(trimmed))
                        {
                            seed_artist_names.push(trimmed.to_string());
                        }
                    }
                }
                if let Some(aid) = artist.artist_id.as_deref() {
                    let raw = extract_spotify_raw_id(aid);
                    if let Ok(parsed) = ArtistId::from_id(raw) {
                        has_artist_id = true;
                        let owned = parsed.into_static();
                        if !seed_artist_ids.contains(&owned) {
                            seed_artist_ids.push(owned);
                        }
                    }
                }
            }

            if has_artist_id || has_artist_name {
                continue;
            }

            let title = song
                .song
                .as_ref()
                .and_then(|s| s.title.as_deref())
                .unwrap_or("");
            let artist = song
                .artists
                .first()
                .and_then(|a| a.artist_name.as_deref())
                .unwrap_or("");
            let query = format!("{} {}", artist, title).trim().to_string();
            if query.is_empty() {
                continue;
            }
            if let Ok(rspotify::model::SearchResult::Tracks(tracks)) = self
                .api_client
                .search(&query, SearchType::Track, None, None, Some(3), Some(0))
                .await
            {
                if let Some(first_track) = tracks.items.into_iter().next() {
                    for a in first_track.artists {
                        if let Some(aid) = a.id {
                            let owned = aid.into_static();
                            if !seed_artist_ids.contains(&owned) {
                                seed_artist_ids.push(owned);
                            }
                        }
                    }
                }
            }
        }

        let mut results: Vec<Song> = Vec::new();

        // 1. Fetch top tracks for seed artists
        for artist_id in seed_artist_ids.iter().take(4) {
            if results.len() >= 30 {
                break;
            }
            if let Ok(tracks) = self
                .api_client
                .artist_top_tracks(artist_id.clone(), Some(Market::FromToken))
                .await
            {
                for track in tracks.into_iter().take(5) {
                    push_unique_recommendation(
                        utils::parse_track(track),
                        &mut results,
                        &mut seen_ids,
                        &mut seen_keys,
                    );
                }
            }
        }

        // 2. Supplement with artist search when artist IDs weren't available (e.g. non-Spotify seeds)
        if results.len() < 15 {
            for artist_name in seed_artist_names.iter().take(3) {
                if results.len() >= 30 {
                    break;
                }
                let query = format!("artist:{}", artist_name);
                if let Ok(rspotify::model::SearchResult::Tracks(tracks)) = self
                    .api_client
                    .search(&query, SearchType::Track, None, None, Some(6), Some(0))
                    .await
                {
                    for track in tracks.items {
                        push_unique_recommendation(
                            utils::parse_track(track),
                            &mut results,
                            &mut seen_ids,
                            &mut seen_keys,
                        );
                    }
                }
            }
        }

        if results.is_empty() {
            return self.get_suggestions().await;
        }

        Ok(results)
    }

    pub async fn get_album_content(
        &self,
        album: Album,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Song>, Pagination)> {
        let mut raw_id = album.album_id;

        // If ID is missing or doesn't look like a spotify ID, search for it
        if let Some(id) = &raw_id {
            if !self.match_id(id.clone()) {
                if let Some(album_name) = album.album_name {
                    let res = self.search(album_name).await?;
                    if let Some(found_album) = res.albums.first() {
                        raw_id = found_album.album_id.clone();
                    } else {
                        raw_id = None;
                    }
                } else {
                    raw_id = None;
                }
            }
        }

        if let Some(id) = raw_id {
            let id = id.replace("app.moosync.spotify:", "");
            let album_id = AlbumId::from_id_or_uri(&id).map_err(|e| e.to_string())?;

            let full_album = self
                .api_client
                .album(album_id.clone(), None)
                .await
                .map_err(|e| format!("Failed to fetch album: {}", e))?;

            let album_tracks = self
                .api_client
                .album_track_manual(
                    album_id,
                    None,
                    Some(pagination.limit),
                    Some(pagination.offset),
                )
                .await
                .map_err(|e| format!("Failed to fetch album tracks: {}", e))?;

            let songs = album_tracks
                .items
                .into_iter()
                .map(|t| {
                    let mut full_track = utils::get_full_track_from_simplified(t);
                    full_track.album = utils::simplify_full_album(full_album.clone());
                    utils::parse_track(full_track)
                })
                .collect();

            Ok((songs, pagination.next_page()))
        } else {
            Err("Could not find album ID".into())
        }
    }

    pub async fn get_artist_content(
        &self,
        artist: Artist,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Song>, Pagination)> {
        if let Some(next_page_token) = &pagination.token {
            // Handle next page logic if token based
            // For now return empty as per original implementation placeholder
            let _tokens: Vec<&str> = next_page_token.split(';').collect();
            return Ok((vec![], pagination.next_page_wtoken(None)));
        }

        let mut raw_id = artist.artist_id;
        if let Some(id) = &raw_id {
            if !self.match_id(id.clone()) {
                if let Some(artist_name) = artist.artist_name {
                    let res = self.search(artist_name).await?;
                    if let Some(found_artist) = res.artists.first() {
                        raw_id = found_artist.artist_id.clone();
                    } else {
                        raw_id = None;
                    }
                } else {
                    raw_id = None;
                }
            }
        }

        if let Some(id) = raw_id {
            let id = id.replace("app.moosync.spotify:", "");
            let artist_id = ArtistId::from_id_or_uri(&id).map_err(|e| e.to_string())?;

            let mut songs = vec![];
            let mut next_page_tokens = vec![];

            let mut albums_stream = self.api_client.artist_albums(artist_id, [], None);
            let mut album_ids = vec![];

            while let Some(Ok(album)) = albums_stream.next().await {
                if let Some(id) = album.id {
                    album_ids.push(id);
                }
            }

            // Process in chunks to avoid huge requests if supported, otherwise loop
            for chunk in album_ids.chunks(20) {
                if let Ok(albums) = self.api_client.albums(chunk.to_vec(), None).await {
                    for a in albums {
                        let simplified_album = utils::simplify_full_album(a.clone());
                        let tracks = a.tracks.items;
                        let parsed = tracks.into_iter().map(|t| {
                            let mut full_track = utils::get_full_track_from_simplified(t);
                            full_track.album = simplified_album.clone();
                            utils::parse_track(full_track)
                        });
                        songs.extend(parsed);

                        if let Some(next) = a.tracks.next {
                            next_page_tokens.push(next);
                        }
                    }
                }
            }

            let next_page_token = next_page_tokens.join(";");
            Ok((songs, pagination.next_page_wtoken(Some(next_page_token))))
        } else {
            Err("Could not find artist ID".into())
        }
    }
}

fn push_unique_recommendation(
    song: Song,
    results: &mut Vec<Song>,
    seen_ids: &mut HashSet<String>,
    seen_keys: &mut HashSet<String>,
) {
    let raw_id = song
        .song
        .as_ref()
        .and_then(|s| s.id.as_deref())
        .map(extract_spotify_raw_id)
        .unwrap_or_default();
    let key = song_identity_key(&song);
    if crate::recommendations_helper::accept_unique_recommendation(
        &raw_id,
        &key,
        seen_ids,
        seen_keys,
        results.len(),
        30,
    ) {
        results.push(song);
    }
}

fn extract_spotify_raw_id(id: &str) -> String {
    crate::recommendations_helper::extract_spotify_raw_id(id)
}

fn song_identity_key(song: &Song) -> String {
    let title = song.song.as_ref().and_then(|s| s.title.as_deref());
    let artist = song.artists.first().and_then(|a| a.artist_name.as_deref());
    crate::recommendations_helper::format_song_identity_key(title, artist)
}
