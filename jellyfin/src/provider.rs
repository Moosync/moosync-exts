//! Moosync `Provider` implementation for Jellyfin/Emby.

use std::collections::HashSet;

use moosync_edk::{
    MoosyncResult,
    api::{
        Provider, get_cache, get_listening_history, get_top_artists, is_online, set_cache,
        set_cache_with_ttl,
    },
    error,
    types::{
        AnalyticsQueryOptions, CustomRequest, CustomRequestResponse, GetListeningHistoryRequest,
        GetRemoteUrlRequest, GetRemoteUrlResponse, GetTopArtistsRequest, Lyrics,
        PlaybackDetailsRequestedRequest, PlaybackDetailsRequestedResponse,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedCoverArtRequest, RequestedCoverArtResponse,
        RequestedLyricsRequest, RequestedLyricsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedRecommendationsRequest, RequestedRecommendationsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse, RequestedSongFromIdRequest,
        RequestedSongFromIdResponse, ScrobbleRequest, SearchResult, Song,
        requested_cover_art_request::Item as CoverItem,
    },
};

use crate::{JellyfinExtension, playlist_epoch, url_parser};
use crate::jellyfin_client::DEFAULT_PAGE_LIMIT;
use crate::mapper::{
    AudioQuality, is_jellyfin_id, map_duration, map_song, next_offset_token, opt_val,
    parse_offset, strip_item_id,
};

const HOUR_SECS: u64 = 3600;
const SEARCH_TTL_SECS: u64 = 7200;
const ARTIST_TTL_SECS: u64 = 86400;
const MAX_RECS: usize = 30;
const MAX_SEEDS: usize = 4;

fn offline_own_key(id: &str, quality: AudioQuality) -> String {
    format!("playback_offline:{id}:{}", quality.as_key())
}

fn offline_fallback_key(title: &str, artist: &str, quality: AudioQuality) -> String {
    format!(
        "playback_offline_fallback:{}:{}:{}",
        title.trim().to_lowercase(),
        artist.trim().to_lowercase(),
        quality.as_key()
    )
}

fn save_offline_playback(key: &str, resp: &PlaybackDetailsRequestedResponse) {
    if let Err(err) = set_cache_with_ttl(key, resp, None) {
        error!("Failed to save offline playback cache for {key}: {err:?}");
    }
}

fn load_offline_playback(key: &str) -> Option<PlaybackDetailsRequestedResponse> {
    get_cache::<PlaybackDetailsRequestedResponse>(key)
        .ok()
        .flatten()
        .filter(|r| !r.url.is_empty())
}

fn song_key(song: &Song) -> String {
    let title = song
        .song
        .as_ref()
        .and_then(|s| s.title.as_deref())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let artist = song
        .artists
        .first()
        .and_then(|a| a.artist_name.as_deref())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    format!("{title}|{artist}")
}

fn push_unique(
    out: &mut Vec<Song>,
    items: Vec<Song>,
    seen_ids: &mut HashSet<String>,
    seen_keys: &mut HashSet<String>,
) {
    for song in items {
        if out.len() >= MAX_RECS {
            break;
        }
        let id = song
            .song
            .as_ref()
            .and_then(|s| s.id.as_deref())
            .map(strip_item_id)
            .unwrap_or_default();
        let key = song_key(&song);
        if (!id.is_empty() && seen_ids.contains(&id)) || (key != "|" && seen_keys.contains(&key)) {
            continue;
        }
        if !id.is_empty() {
            seen_ids.insert(id);
        }
        if key != "|" {
            seen_keys.insert(key);
        }
        out.push(song);
    }
}

fn analytics_seed_queries() -> Vec<(String, String)> {
    let mut queries = Vec::new();
    if let Ok(history) = get_listening_history(GetListeningHistoryRequest {
        options: Some(AnalyticsQueryOptions {
            limit: Some(10),
            ..Default::default()
        }),
    }) {
        for entry in history.entries.into_iter().filter(|e| !e.skipped) {
            if let Some(song) = entry.song {
                let title = song
                    .song
                    .as_ref()
                    .and_then(|s| s.title.as_deref())
                    .unwrap_or("")
                    .trim();
                let artist = song
                    .artists
                    .first()
                    .and_then(|a| a.artist_name.as_deref())
                    .unwrap_or("")
                    .trim();
                if !title.is_empty() {
                    queries.push((title.to_string(), artist.to_string()));
                }
            }
        }
    }
    if queries.len() < MAX_SEEDS
        && let Ok(top) = get_top_artists(GetTopArtistsRequest {
            options: Some(AnalyticsQueryOptions {
                limit: Some(4),
                ..Default::default()
            }),
        })
    {
        for a in top.artists {
            let name = a.artist_name.trim();
            if !name.is_empty() {
                queries.push((name.to_string(), String::new()));
            }
        }
    }
    queries
}

impl JellyfinExtension {
    fn generate_recommendations(&self, related: &[Song]) -> MoosyncResult<Vec<Song>> {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        let mut seed_ids = Vec::new();

        let client = self.client.lock().unwrap();
        for song in related {
            let raw_id = song
                .song
                .as_ref()
                .and_then(|s| s.id.as_deref())
                .unwrap_or("");
            if !raw_id.is_empty() && is_jellyfin_id(raw_id) {
                let clean = strip_item_id(raw_id);
                seen_ids.insert(clean.clone());
                if seed_ids.len() < MAX_SEEDS {
                    seed_ids.push(clean);
                }
            } else {
                let key = song_key(song);
                if key != "|" {
                    seen_keys.insert(key);
                }
                if seed_ids.len() < MAX_SEEDS {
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
                    if !title.is_empty()
                        && let Ok(Some(found)) = client.find_song(title, artist)
                        && let Some(id) = found.id.filter(|id| !seed_ids.contains(id))
                    {
                        seed_ids.push(id);
                    }
                }
            }
        }
        if related.is_empty() {
            for (title, artist) in analytics_seed_queries().into_iter().take(MAX_SEEDS) {
                if seed_ids.len() >= MAX_SEEDS {
                    break;
                }
                if let Ok(Some(found)) = client.find_song(&title, &artist)
                    && let Some(id) = found.id.filter(|id| !seed_ids.contains(id))
                {
                    seed_ids.push(id);
                }
            }
            if let Ok(ids) = client.get_seed_ids(MAX_SEEDS as u64) {
                for id in ids {
                    if seed_ids.len() < MAX_SEEDS && !seed_ids.contains(&id) {
                        seed_ids.push(id);
                    }
                }
            }
        }
        let mut results = Vec::new();
        for seed in &seed_ids {
            if results.len() >= MAX_RECS {
                break;
            }
            if let Ok(mix) = client.get_instant_mix(seed, 20) {
                push_unique(&mut results, mix, &mut seen_ids, &mut seen_keys);
            }
        }
        if results.len() < MAX_RECS
            && let Ok(discovery) = client.get_discovery_songs(MAX_RECS as u64)
        {
            push_unique(&mut results, discovery, &mut seen_ids, &mut seen_keys);
        }
        Ok(results)
    }
}

impl Provider for JellyfinExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim().to_string();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }
        let server_url = self
            .client
            .lock()
            .unwrap()
            .session
            .as_ref()
            .map(|s| s.server_url.clone())
            .unwrap_or_else(|| self.state.lock().unwrap().settings.server_url.clone());
        let query_kind = url_parser::classify_query(&query, &server_url);
        if matches!(
            query_kind,
            url_parser::JellyfinQuery::ForeignUrl | url_parser::JellyfinQuery::UnsupportedServerUrl
        ) {
            return Ok(RequestedSearchResultResponse::default());
        }
        let scope = self.cache_scope()?;
        if let url_parser::JellyfinQuery::ItemId(item_id) = query_kind {
            let key = format!("{scope}:search:url:{}", item_id.to_lowercase());
            if let Ok(Some(c)) = get_cache::<SearchResult>(&key) {
                return Ok(RequestedSearchResultResponse {
                    songs: c.songs,
                    playlists: c.playlists,
                    artists: c.artists,
                    albums: c.albums,
                });
            }
            let res = self.client.lock().unwrap().resolve_item_as_search(&item_id)?;
            if !res.songs.is_empty()
                || !res.albums.is_empty()
                || !res.artists.is_empty()
                || !res.playlists.is_empty()
            {
                let _ = set_cache_with_ttl(&key, &res, Some(SEARCH_TTL_SECS));
            }
            return Ok(RequestedSearchResultResponse {
                songs: res.songs,
                playlists: res.playlists,
                artists: res.artists,
                albums: res.albums,
            });
        }
        let lib = self
            .state
            .lock()
            .unwrap()
            .settings
            .active_library_id()
            .map(str::to_string);
        let key = format!(
            "{scope}:search:{}:{}",
            lib.as_deref().unwrap_or("all"),
            query.to_lowercase()
        );
        if let Ok(Some(c)) = get_cache::<SearchResult>(&key) {
            return Ok(RequestedSearchResultResponse {
                songs: c.songs,
                playlists: c.playlists,
                artists: c.artists,
                albums: c.albums,
            });
        }
        let res = self.client.lock().unwrap().search(&query, lib.as_deref())?;
        if !res.songs.is_empty()
            || !res.albums.is_empty()
            || !res.artists.is_empty()
            || !res.playlists.is_empty()
        {
            let _ = set_cache_with_ttl(&key, &res, Some(SEARCH_TTL_SECS));
        }
        Ok(RequestedSearchResultResponse {
            songs: res.songs,
            playlists: res.playlists,
            artists: res.artists,
            albums: res.albums,
        })
    }

    fn requested_playlists(
        &self,
        req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let scope = self.cache_scope()?;
        let include_virtual = self.state.lock().unwrap().settings.virtual_playlists;
        let key = format!("{scope}:playlists:{include_virtual}");
        if !req.refresh
            && let Ok(Some(c)) = get_cache::<RequestedPlaylistsResponse>(&key)
        {
            return Ok(c);
        }
        let resp = RequestedPlaylistsResponse {
            playlists: self.client.lock().unwrap().get_playlists(include_virtual)?,
        };
        if !resp.playlists.is_empty() {
            let _ = set_cache_with_ttl(&key, &resp, Some(HOUR_SECS));
        }
        Ok(resp)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let id = strip_item_id(&req.id);
        let scope = self.cache_scope()?;
        let epoch = playlist_epoch(&scope, &id);
        let key = format!(
            "{scope}:pl:{id}:e{epoch}:{}",
            req.page_token.as_deref().unwrap_or("0")
        );
        if !req.refresh
            && let Ok(Some(c)) = get_cache::<RequestedPlaylistSongsResponse>(&key)
        {
            return Ok(c);
        }
        let lib = self
            .state
            .lock()
            .unwrap()
            .settings
            .active_library_id()
            .map(str::to_string);
        let start = parse_offset(req.page_token.as_deref());
        let (songs, total) = self.client.lock().unwrap().get_playlist_items(
            &id,
            lib.as_deref(),
            start,
            DEFAULT_PAGE_LIMIT,
        )?;
        let resp = RequestedPlaylistSongsResponse {
            next_page_token: next_offset_token(start, songs.len(), total),
            songs,
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&key, &resp, Some(HOUR_SECS));
        }
        Ok(resp)
    }

    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.ok_or("No album provided")?;
        let scope = self.cache_scope()?;
        let akey = album
            .album_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(strip_item_id)
            .or_else(|| album.album_name.clone())
            .unwrap_or_default();
        let key = format!(
            "{scope}:alb:{akey}:{}",
            req.page_token.as_deref().unwrap_or("0")
        );
        if let Ok(Some(c)) = get_cache::<RequestedAlbumSongsResponse>(&key) {
            return Ok(c);
        }
        let start = parse_offset(req.page_token.as_deref());
        let (songs, total) = self
            .client
            .lock()
            .unwrap()
            .get_album_items(&album, start, DEFAULT_PAGE_LIMIT)?;
        let resp = RequestedAlbumSongsResponse {
            next_page_token: next_offset_token(start, songs.len(), total),
            songs,
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&key, &resp, Some(ARTIST_TTL_SECS));
        }
        Ok(resp)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.ok_or("No artist provided")?;
        let scope = self.cache_scope()?;
        let akey = artist
            .artist_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(strip_item_id)
            .or_else(|| artist.artist_name.clone())
            .unwrap_or_default();
        let key = format!(
            "{scope}:art:{akey}:{}",
            req.page_token.as_deref().unwrap_or("0")
        );
        if let Ok(Some(c)) = get_cache::<RequestedArtistSongsResponse>(&key) {
            return Ok(c);
        }
        let start = parse_offset(req.page_token.as_deref());
        let (songs, total) = self
            .client
            .lock()
            .unwrap()
            .get_artist_items(&artist, start, DEFAULT_PAGE_LIMIT)?;
        let resp = RequestedArtistSongsResponse {
            next_page_token: next_offset_token(start, songs.len(), total),
            songs,
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&key, &resp, Some(ARTIST_TTL_SECS));
        }
        Ok(resp)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("No song provided")?;
        let inner = song.song.as_ref().ok_or("No inner song provided")?;
        let settings = self.state.lock().unwrap().settings.clone();
        let quality = settings.audio_quality;
        if self.is_own_song(&song) {
            let raw = inner
                .playback_url
                .as_ref()
                .map(|p| p.url.as_str())
                .or(inner.id.as_deref())
                .ok_or("No song id")?;
            let id = strip_item_id(raw);
            let offline_key = offline_own_key(&id, quality);
            match self.client.lock().unwrap().stream_url(&id, quality) {
                Ok(url) => {
                    let resp = PlaybackDetailsRequestedResponse {
                        duration: inner.duration.clone(),
                        url,
                        decryption_key: None,
                        expires_at: None,
                        cache_key: Some(format!("jellyfin:{id}:{}", quality.as_key())),
                        widevine: None,
                    };
                    save_offline_playback(&offline_key, &resp);
                    return Ok(resp);
                }
                Err(err) => {
                    if let Some(cached) = load_offline_playback(&offline_key) {
                        return Ok(cached);
                    }
                    return Err(err);
                }
            }
        }

        if !settings.fallback_playback {
            return Err("Not a Jellyfin/Emby song".into());
        }
        let title = inner.title.as_deref().unwrap_or("");
        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or("");
        let fallback_key = offline_fallback_key(title, artist, quality);
        if !is_online() {
            return load_offline_playback(&fallback_key)
                .ok_or_else(|| "Offline and no cached Jellyfin/Emby playback details found".into());
        }

        let resolved: MoosyncResult<(String, PlaybackDetailsRequestedResponse)> = {
            let client = self.client.lock().unwrap();
            let found = client
                .find_song(title, artist)?
                .ok_or("Track not found on Jellyfin/Emby")?;
            let id = found.id.ok_or("Matched item missing id")?;
            let duration = map_duration(
                opt_val(&found.run_time_ticks).and_then(|t| u64::try_from(t).ok()),
            )
            .or_else(|| inner.duration.clone());
            Ok((
                id.clone(),
                PlaybackDetailsRequestedResponse {
                    duration,
                    url: client.stream_url(&id, quality)?,
                    decryption_key: None,
                    expires_at: None,
                    cache_key: Some(format!("jellyfin:{id}:{}", quality.as_key())),
                    widevine: None,
                },
            ))
        };
        match resolved {
            Ok((id, resp)) => {
                save_offline_playback(&offline_own_key(&id, quality), &resp);
                save_offline_playback(&fallback_key, &resp);
                Ok(resp)
            }
            Err(err) => {
                if let Some(cached) = load_offline_playback(&fallback_key) {
                    return Ok(cached);
                }
                Err(err)
            }
        }
    }

    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        if req.request_id.trim().is_empty() {
            return Err("No request_id provided".into());
        }
        let quality = self.state.lock().unwrap().settings.audio_quality;
        let url = self
            .client
            .lock()
            .unwrap()
            .stream_url(&req.request_id, quality)?;
        Ok(CustomRequestResponse {
            mime_type: None,
            data: None,
            redirect_url: Some(url),
        })
    }

    fn requested_song_from_id(
        &self,
        req: RequestedSongFromIdRequest,
    ) -> MoosyncResult<RequestedSongFromIdResponse> {
        let id = strip_item_id(&req.id);
        let scope = self.cache_scope()?;
        let key = format!("{scope}:song:{id}");
        if let Ok(Some(c)) = get_cache::<Song>(&key) {
            return Ok(RequestedSongFromIdResponse { song: Some(c) });
        }
        let song = {
            let client = self.client.lock().unwrap();
            let url = client.require_session()?.server_url.clone();
            map_song(&url, &client.get_item(&id)?)
        };
        let _ = set_cache(&key, &song);
        Ok(RequestedSongFromIdResponse { song: Some(song) })
    }

    fn get_remote_url(&self, req: GetRemoteUrlRequest) -> MoosyncResult<GetRemoteUrlResponse> {
        let id = req
            .song
            .and_then(|s| s.song)
            .and_then(|i| i.id)
            .ok_or("No song id provided")?;
        Ok(GetRemoteUrlResponse {
            url: self.client.lock().unwrap().remote_url(&id)?,
        })
    }

    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let scope = self.cache_scope()?;
        let pieces: Vec<&str> = req
            .related_songs
            .iter()
            .map(|s| {
                s.song
                    .as_ref()
                    .and_then(|i| i.id.as_deref().or(i.title.as_deref()))
                    .unwrap_or("")
            })
            .take(12)
            .collect();
        let fp = if pieces.is_empty() {
            "explore".to_string()
        } else {
            pieces.join(",")
        };
        let key = format!("{scope}:recs:{fp}");
        if !req.refresh
            && let Ok(Some(c)) = get_cache::<RequestedRecommendationsResponse>(&key)
        {
            return Ok(c);
        }
        let resp = RequestedRecommendationsResponse {
            songs: self.generate_recommendations(&req.related_songs)?,
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&key, &resp, Some(HOUR_SECS));
        }
        Ok(resp)
    }

    fn requested_cover_art(
        &self,
        req: RequestedCoverArtRequest,
    ) -> MoosyncResult<RequestedCoverArtResponse> {
        let Some(item) = req.item else {
            return Ok(RequestedCoverArtResponse {
                cover_urls: Vec::new(),
            });
        };
        let Ok(scope) = self.cache_scope() else {
            return Ok(RequestedCoverArtResponse {
                cover_urls: Vec::new(),
            });
        };
        let (kind, kval, is_ours, search_pair) = match &item {
            CoverItem::Song(song) => {
                let title = song
                    .song
                    .as_ref()
                    .and_then(|i| i.title.as_deref())
                    .unwrap_or("");
                let artist = song
                    .artists
                    .first()
                    .and_then(|a| a.artist_name.as_deref())
                    .unwrap_or("");
                let ours = self.is_own_song(song);
                let k = if ours {
                    strip_item_id(
                        song.song
                            .as_ref()
                            .and_then(|i| i.id.as_deref())
                            .unwrap_or(""),
                    )
                } else {
                    format!("{title}|{artist}").to_lowercase()
                };
                ("song", k, ours, ("Audio", format!("{title} {artist}")))
            }
            CoverItem::Album(album) => {
                let raw = album.album_id.as_deref().unwrap_or("");
                let name = album.album_name.as_deref().unwrap_or("");
                let ours = is_jellyfin_id(raw)
                    || album
                        .extension
                        .as_deref()
                        .is_some_and(|e| e.contains("jellyfin"));
                (
                    "album",
                    if ours {
                        strip_item_id(raw)
                    } else {
                        name.to_lowercase()
                    },
                    ours,
                    ("MusicAlbum", name.to_string()),
                )
            }
            CoverItem::Artist(artist) => {
                let raw = artist.artist_id.as_deref().unwrap_or("");
                let name = artist.artist_name.as_deref().unwrap_or("");
                let ours = is_jellyfin_id(raw)
                    || artist
                        .extension
                        .as_deref()
                        .is_some_and(|e| e.contains("jellyfin"));
                (
                    "artist",
                    if ours {
                        strip_item_id(raw)
                    } else {
                        name.to_lowercase()
                    },
                    ours,
                    ("MusicArtist", name.to_string()),
                )
            }
        };
        let key = format!("{scope}:cover:{kind}:{kval}");
        if let Ok(Some(c)) = get_cache::<RequestedCoverArtResponse>(&key) {
            return Ok(c);
        }
        let cross = {
            let mut state = self.state.lock().unwrap();
            if !state.attempted_covers.insert(key.clone()) {
                return Ok(RequestedCoverArtResponse {
                    cover_urls: Vec::new(),
                });
            }
            state.settings.cross_provider_metadata
        };
        let client = self.client.lock().unwrap();
        let urls = if is_ours {
            client
                .get_item(&kval)
                .map(|dto| client.cover_art_urls(&dto))
                .unwrap_or_default()
        } else if cross && !search_pair.1.trim().is_empty() {
            client
                .search_cover_art(search_pair.0, search_pair.1.trim())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let resp = RequestedCoverArtResponse { cover_urls: urls };
        if !resp.cover_urls.is_empty() {
            let _ = set_cache(&key, &resp);
        }
        Ok(resp)
    }

    fn requested_lyrics(
        &self,
        req: RequestedLyricsRequest,
    ) -> MoosyncResult<RequestedLyricsResponse> {
        let Some(song) = req.song.as_ref() else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let Some(inner) = song.song.as_ref() else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let Ok(scope) = self.cache_scope() else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let is_ours = self.is_own_song(song);
        let cross = self.state.lock().unwrap().settings.cross_provider_metadata;
        let item_id = if is_ours {
            strip_item_id(inner.id.as_deref().unwrap_or(""))
        } else if cross {
            let title = inner.title.as_deref().unwrap_or("");
            let artist = song
                .artists
                .first()
                .and_then(|a| a.artist_name.as_deref())
                .unwrap_or("");
            if title.is_empty() {
                return Ok(RequestedLyricsResponse { lyrics: None });
            }
            match self
                .client
                .lock()
                .unwrap()
                .find_song(title, artist)
                .ok()
                .flatten()
                .and_then(|i| i.id)
            {
                Some(id) => id,
                None => return Ok(RequestedLyricsResponse { lyrics: None }),
            }
        } else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let key = format!("{scope}:lyrics:{item_id}");
        if let Ok(Some(c)) = get_cache::<Lyrics>(&key) {
            return Ok(RequestedLyricsResponse { lyrics: Some(c) });
        }
        let lyrics = self.client.lock().unwrap().get_lyrics(&item_id)?;
        if let Some(ref l) = lyrics {
            let _ = set_cache(&key, l);
        }
        Ok(RequestedLyricsResponse { lyrics })
    }

    fn scrobble(&self, req: ScrobbleRequest) -> MoosyncResult<()> {
        let Some(song) = req.song else {
            return Ok(());
        };
        if !self.is_own_song(&song) || !self.state.lock().unwrap().settings.playback_reporting {
            return Ok(());
        }
        if let Some(id) = song.song.and_then(|s| s.id) {
            let client = self.client.lock().unwrap();
            if client.session.is_some() {
                client.mark_played(&id)?;
            }
        }
        Ok(())
    }
}
