//! Moosync `Provider` implementation for Jellyfin/Emby.

use moosync_edk::{
    MoosyncResult,
    api::{Provider, get_cache, is_online, set_cache, set_cache_with_ttl},
    error,
    types::{
        CustomRequest, CustomRequestResponse, GetRemoteUrlRequest, GetRemoteUrlResponse, Lyrics,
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
    warn,
};

use crate::jellyfin_client::{DEFAULT_PAGE_LIMIT, JellyfinClient};
use crate::mapper::{
    AudioQuality, is_jellyfin_id, map_duration, map_song, next_offset_token, opt_val,
    parse_offset, strip_item_id,
};
use crate::recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds, history_fingerprint,
    normalize_jellyfin_song_id, resolve_recommendation_limit, sample_diverse_seeds,
};
use crate::{JellyfinExtension, playlist_epoch, url_parser};

const HOUR_SECS: u64 = 3600;
const HISTORY_RECS_TTL_SECS: u64 = 1800;
const SEARCH_TTL_SECS: u64 = 7200;
const ARTIST_TTL_SECS: u64 = 86400;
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

impl JellyfinExtension {
    /// Resolves up to `MAX_SEEDS` Jellyfin item IDs from native IDs, title search, or server seeds.
    fn resolve_seed_ids(
        &self,
        client: &JellyfinClient,
        seed_songs: &[Song],
        is_explore: bool,
    ) -> Vec<String> {
        let mut seed_ids = Vec::new();
        let mut fallback_seeds = Vec::new();

        for song in sample_diverse_seeds(seed_songs, MAX_SEEDS * 2) {
            if seed_ids.len() >= MAX_SEEDS {
                break;
            }
            let raw_id = song
                .song
                .as_ref()
                .and_then(|s| s.id.as_deref())
                .unwrap_or("");
            if !raw_id.is_empty() && (is_jellyfin_id(raw_id) || self.is_own_song(song)) {
                let clean = normalize_jellyfin_song_id(raw_id);
                if !clean.is_empty() && !seed_ids.contains(&clean) {
                    seed_ids.push(clean);
                }
            } else {
                fallback_seeds.push(song);
            }
        }

        for song in fallback_seeds {
            if seed_ids.len() >= MAX_SEEDS {
                break;
            }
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
            if title.is_empty() {
                continue;
            }
            match client.find_song(title, artist) {
                Ok(Some(found)) => {
                    if let Some(id) = found.id.filter(|id| !seed_ids.contains(id)) {
                        seed_ids.push(id);
                    }
                }
                Ok(None) => {}
                Err(err) => warn!("Jellyfin seed search failed for '{title}': {err}"),
            }
        }

        if is_explore && seed_ids.len() < MAX_SEEDS {
            match client.get_seed_ids(MAX_SEEDS as u64) {
                Ok(ids) => {
                    for id in ids {
                        if seed_ids.len() < MAX_SEEDS && !seed_ids.contains(&id) {
                            seed_ids.push(id);
                        }
                    }
                }
                Err(err) => warn!("Jellyfin server seed lookup failed: {err}"),
            }
        }

        seed_ids
    }

    /// Generates Jellyfin/Emby recommendations from instant mixes and library discovery fallback.
    fn generate_recommendations(
        &self,
        seed_songs: &[Song],
        is_explore: bool,
        opts: &RecommendationOptions<'_>,
    ) -> MoosyncResult<Vec<Song>> {
        let mut collector = RecommendationCollector::from_request(seed_songs, opts);
        let client = self.client.lock().unwrap();
        let seed_ids = self.resolve_seed_ids(&client, seed_songs, is_explore);

        let per_seed_limit = u64::try_from(opts.limit.min(20)).unwrap_or(20);
        for seed in &seed_ids {
            if collector.is_full() {
                break;
            }
            match client.get_instant_mix(seed, per_seed_limit) {
                Ok(mix) => collector.extend_unique(mix),
                Err(err) => warn!("Jellyfin instant mix failed for {seed}: {err}"),
            }
        }
        if !collector.is_full() {
            match client.get_discovery_songs(opts.limit as u64) {
                Ok(discovery) => collector.extend_unique(discovery),
                Err(err) => warn!("Jellyfin discovery fallback failed: {err}"),
            }
        }
        Ok(collector.into_songs())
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

    /// Generates cached Jellyfin/Emby recommendations with exclusions and limit applied.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let scope = self.cache_scope()?;
        let has_related = !req.related_songs.is_empty();
        let limit = resolve_recommendation_limit(req.limit);
        let opts = RecommendationOptions {
            exclude_song_ids: &req.exclude_song_ids,
            exclude_titles_artists: &req.exclude_titles_artists,
            limit,
        };
        let (key, ttl_secs) = if has_related {
            (
                format!("{scope}:recs:history:{}", history_fingerprint(&req.related_songs)),
                HISTORY_RECS_TTL_SECS,
            )
        } else {
            (format!("{scope}:recs:explore"), HOUR_SECS)
        };
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&key)
        {
            let filtered =
                RecommendationCollector::filter_cached(cached.songs, &req.related_songs, &opts);
            if !filtered.is_empty() {
                return Ok(RequestedRecommendationsResponse { songs: filtered });
            }
        }

        let analytics_seeds = if has_related {
            Vec::new()
        } else {
            build_analytics_seeds()
        };
        let seed_source: &[Song] = if has_related {
            &req.related_songs
        } else {
            &analytics_seeds
        };
        let resp = RequestedRecommendationsResponse {
            songs: self.generate_recommendations(seed_source, !has_related, &opts)?,
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&key, &resp, Some(ttl_secs));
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
