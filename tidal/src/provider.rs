//! Moosync `Provider` implementation delegating to `tidalrs::TidalClient` (v1 API).

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{Provider, unix_timestamp},
    cache::{get_cache, set_cache_with_ttl},
    info,
    types::{
        GetRemoteUrlRequest, GetRemoteUrlResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, RequestedAlbumSongsRequest,
        RequestedAlbumSongsResponse, RequestedArtistSongsRequest, RequestedArtistSongsResponse,
        RequestedCoverArtRequest, RequestedCoverArtResponse, RequestedLyricsRequest,
        RequestedLyricsResponse, RequestedPlaylistSongsRequest, RequestedPlaylistSongsResponse,
        RequestedPlaylistsRequest, RequestedPlaylistsResponse, RequestedRecommendationsRequest,
        RequestedRecommendationsResponse, RequestedSearchResultRequest,
        RequestedSearchResultResponse, RequestedSongFromIdRequest, RequestedSongFromIdResponse,
        Song,
    },
    warn,
};
use tidalrs::SearchQuery;

use crate::TidalExtension;
use crate::cache_keys::{
    self, ARTIST_CACHE_TTL_SECS, LIST_CACHE_TTL_SECS, RECOMMENDATIONS_EXPLORE_TTL_SECS,
    RECOMMENDATIONS_HISTORY_TTL_SECS, SEARCH_CACHE_TTL_SECS,
};
use crate::extra_api::{fetch_artist_top_tracks, fetch_favorite_playlists};
use crate::mapper::{
    VIRTUAL_FAVORITE_TRACKS_ID, tidal_album_to_album, tidal_artist_to_artist,
    tidal_playlist_to_playlist, tidal_track_to_song, virtual_favorite_tracks_playlist,
};
use crate::matching::{
    MatchCandidate, parse_album_id, parse_artist_id, parse_native_track_id, parse_playlist_id,
    parse_track_id, select_best_match, strip_package_prefix,
};
use crate::pagination::{DEFAULT_PAGE_SIZE, next_page_token, parse_offset};
use crate::recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds,
    collect_top_artist_names, history_fingerprint, resolve_recommendation_limit,
    sample_diverse_seeds,
};
use crate::url_parser::{TidalQuery, TidalTarget, classify_query};

impl TidalExtension {
    pub(crate) fn active_token_and_country(&self) -> Option<(String, String)> {
        let session = self.session.lock().unwrap().clone()?;
        let cc = session.country_code.unwrap_or_else(|| "US".to_string());
        Some((session.access_token, cc))
    }

    pub(crate) fn find_matching_track_id(&self, song: &Song) -> Option<u64> {
        let inner = song.song.as_ref()?;
        let title = inner.title.as_deref()?.trim();
        if title.is_empty() {
            return None;
        }
        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or("");
        let query = format!("{title} {artist}");
        self.ensure_catalog_auth();
        let results = {
            let client = self.client.lock().unwrap();
            block_on(client.search(SearchQuery::new(query.trim()))).ok()?
        };
        let candidates: Vec<MatchCandidate> = results
            .tracks
            .items
            .iter()
            .map(|t| MatchCandidate {
                id: t.id,
                title: t.title.clone(),
                artist: t.artists.first().map(|a| a.name.clone()).unwrap_or_default(),
                duration_secs: Some(t.duration),
            })
            .collect();
        let duration = inner
            .duration
            .as_ref()
            .and_then(|d| u32::try_from(d.seconds).ok());
        select_best_match(title, artist, duration, &candidates)
    }

    pub(crate) fn resolve_track_id_for_song(&self, song: &Song) -> MoosyncResult<u64> {
        let inner = song.song.as_ref().ok_or("Missing inner song")?;
        if let Some(raw_id) = inner.id.as_deref()
            && let Some(id) = parse_native_track_id(raw_id, inner.extension.as_deref())
        {
            return Ok(id);
        }
        if let Some(url) = inner.url.as_deref()
            && let TidalQuery::Target(TidalTarget::Track(id)) = classify_query(url)
        {
            return Ok(id);
        }
        Err("Song does not belong to TIDAL".into())
    }
    /// Resolves up to `max_seeds` unique TIDAL track IDs, preferring direct TIDAL IDs before search.
    fn resolve_seed_track_ids(&self, songs: &[Song], max_seeds: usize) -> Vec<u64> {
        let sampled = sample_diverse_seeds(songs, max_seeds);
        let mut native_ids = Vec::new();
        let mut fallback_songs = Vec::new();

        for song in sampled {
            if let Ok(id) = self.resolve_track_id_for_song(song) {
                if !native_ids.contains(&id) {
                    native_ids.push(id);
                }
            } else {
                fallback_songs.push(song);
            }
        }

        for song in fallback_songs {
            if native_ids.len() >= max_seeds {
                break;
            }
            if let Some(id) = self.find_matching_track_id(song)
                && !native_ids.contains(&id)
            {
                native_ids.push(id);
            }
        }

        native_ids
    }

    /// Supplements sparse Explore seeds by searching top affinity artist names on TIDAL.
    fn append_top_artist_seed_ids(&self, seed_track_ids: &mut Vec<u64>, max_seeds: usize) {
        for artist_name in collect_top_artist_names(3) {
            if seed_track_ids.len() >= max_seeds {
                break;
            }
            let search_res = {
                let client = self.client.lock().unwrap();
                block_on(client.search(SearchQuery::new(&artist_name)))
            };
            match search_res {
                Ok(res) => {
                    if let Some(first_track) = res.tracks.items.first()
                        && !seed_track_ids.contains(&first_track.id)
                    {
                        seed_track_ids.push(first_track.id);
                    }
                }
                Err(err) => {
                    warn!("TIDAL top-artist seed search failed for '{artist_name}': {err}");
                }
            }
        }
    }
}

impl Provider for TidalExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let query_kind = classify_query(query);
        if matches!(query_kind, TidalQuery::ForeignUrl) {
            return Ok(RequestedSearchResultResponse::default());
        }

        let cache_key = cache_keys::search(query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        self.ensure_catalog_auth();
        let date_added = unix_timestamp().unwrap_or(0) as i64;
        let response = match query_kind {
            TidalQuery::Target(TidalTarget::Track(id)) => {
                let track = {
                    let client = self.client.lock().unwrap();
                    block_on(client.track(id))
                        .map_err(|e| format!("TIDAL track lookup failed: {e}"))?
                };
                RequestedSearchResultResponse {
                    songs: vec![tidal_track_to_song(&track, date_added)],
                    ..Default::default()
                }
            }
            TidalQuery::Target(TidalTarget::Album(id)) => {
                let (album, tracks) = {
                    let client = self.client.lock().unwrap();
                    let album = block_on(client.album(id))
                        .map_err(|e| format!("TIDAL album lookup failed: {e}"))?;
                    let tracks = block_on(client.album_tracks(id, Some(0), Some(100)))
                        .map_err(|e| format!("TIDAL album tracks lookup failed: {e}"))?;
                    (album, tracks)
                };
                RequestedSearchResultResponse {
                    songs: tracks
                        .items
                        .iter()
                        .map(|t| tidal_track_to_song(t, date_added))
                        .collect(),
                    albums: vec![tidal_album_to_album(&album)],
                    ..Default::default()
                }
            }
            TidalQuery::Target(TidalTarget::Artist(id)) => {
                let artist = {
                    let client = self.client.lock().unwrap();
                    block_on(client.artist(id))
                        .map_err(|e| format!("TIDAL artist lookup failed: {e}"))?
                };
                RequestedSearchResultResponse {
                    artists: vec![tidal_artist_to_artist(&artist)],
                    ..Default::default()
                }
            }
            TidalQuery::Target(TidalTarget::Playlist(uuid)) => {
                let (playlist, tracks) = {
                    let client = self.client.lock().unwrap();
                    let playlist = block_on(client.playlist(&uuid))
                        .map_err(|e| format!("TIDAL playlist lookup failed: {e}"))?;
                    let tracks = block_on(client.playlist_tracks(&uuid, Some(0), Some(100)))
                        .map_err(|e| format!("TIDAL playlist tracks lookup failed: {e}"))?;
                    (playlist, tracks)
                };
                RequestedSearchResultResponse {
                    songs: tracks
                        .items
                        .iter()
                        .map(|t| tidal_track_to_song(t, date_added))
                        .collect(),
                    playlists: vec![tidal_playlist_to_playlist(&playlist)],
                    ..Default::default()
                }
            }
            TidalQuery::ForeignUrl => RequestedSearchResultResponse::default(),
            TidalQuery::SearchTerm => {
                info!("TIDAL search: {query}");
                let results = {
                    let client = self.client.lock().unwrap();
                    block_on(client.search(SearchQuery::new(query)))
                        .map_err(|e| format!("TIDAL search failed: {e}"))?
                };
                RequestedSearchResultResponse {
                    songs: results
                        .tracks
                        .items
                        .iter()
                        .map(|t| tidal_track_to_song(t, date_added))
                        .collect(),
                    albums: results
                        .albums
                        .items
                        .iter()
                        .map(tidal_album_to_album)
                        .collect(),
                    artists: results
                        .artists
                        .items
                        .iter()
                        .map(tidal_artist_to_artist)
                        .collect(),
                    playlists: results
                        .playlists
                        .items
                        .iter()
                        .map(tidal_playlist_to_playlist)
                        .collect(),
                }
            }
        };

        if !response.songs.is_empty()
            || !response.albums.is_empty()
            || !response.artists.is_empty()
            || !response.playlists.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &response, Some(SEARCH_CACHE_TTL_SECS));
        }
        Ok(response)
    }

    fn requested_song_from_id(
        &self,
        req: RequestedSongFromIdRequest,
    ) -> MoosyncResult<RequestedSongFromIdResponse> {
        let Some(track_id) = parse_track_id(&req.id) else {
            return Ok(RequestedSongFromIdResponse { song: None });
        };
        let cache_key = cache_keys::song(track_id);
        if let Ok(Some(cached)) = get_cache::<Song>(&cache_key) {
            return Ok(RequestedSongFromIdResponse { song: Some(cached) });
        }
        self.ensure_catalog_auth();
        let track = {
            let client = self.client.lock().unwrap();
            block_on(client.track(track_id)).map_err(|e| format!("TIDAL track fetch failed: {e}"))?
        };
        let song = tidal_track_to_song(&track, unix_timestamp().unwrap_or(0) as i64);
        let _ = set_cache_with_ttl(&cache_key, &song, Some(LIST_CACHE_TTL_SECS));
        Ok(RequestedSongFromIdResponse { song: Some(song) })
    }

    fn get_remote_url(&self, req: GetRemoteUrlRequest) -> MoosyncResult<GetRemoteUrlResponse> {
        let song = req.song.ok_or("Missing song")?;
        let track_id = self.resolve_track_id_for_song(&song)?;
        Ok(GetRemoteUrlResponse {
            url: format!("https://tidal.com/browse/track/{track_id}"),
        })
    }

    fn requested_playlists(
        &self,
        req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let Some(session) = self.session.lock().unwrap().clone() else {
            return Err("Not logged in to TIDAL".into());
        };
        let Some(user_id) = session.user_id else {
            return Err("TIDAL session missing user id".into());
        };
        let cache_key = cache_keys::playlists(user_id);
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key)
        {
            return Ok(cached);
        }

        let (user_lists, fav_count) = {
            let client = self.client.lock().unwrap();
            let lists = block_on(client.user_playlists(Some(0), Some(100)))
                .map_err(|e| format!("TIDAL user playlists failed: {e}"))?;
            let favs = block_on(client.favorite_tracks(Some(0), Some(50), None, None)).ok();
            let count = favs.as_ref().map(|f| f.total).unwrap_or(0);
            if let Some(fav_page) = favs {
                let mut state = self.state.lock().unwrap();
                state.favorite_ids.clear();
                for fav in fav_page.items {
                    state.favorite_ids.insert(fav.item.id);
                }
            }
            (lists.items, count)
        };

        let mut playlists = vec![virtual_favorite_tracks_playlist(fav_count)];
        for pl in &user_lists {
            playlists.push(tidal_playlist_to_playlist(pl));
        }

        let country = session.country_code.unwrap_or_else(|| "US".to_string());
        if let Ok(fav_playlists) =
            fetch_favorite_playlists(&session.access_token, &country, user_id, 50)
        {
            for pl in fav_playlists {
                if !user_lists.iter().any(|existing| existing.uuid == pl.uuid) {
                    playlists.push(tidal_playlist_to_playlist(&pl));
                }
            }
        }

        let resp = RequestedPlaylistsResponse { playlists };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(LIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let clean_id = strip_package_prefix(&req.id);
        let cache_key = cache_keys::playlist_songs(clean_id, req.page_token.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
            return Ok(cached);
        }
        let offset = parse_offset(req.page_token.as_deref());
        let date_added = unix_timestamp().unwrap_or(0) as i64;

        let (songs, next) = if clean_id == VIRTUAL_FAVORITE_TRACKS_ID {
            let page = {
                let client = self.client.lock().unwrap();
                block_on(client.favorite_tracks(Some(offset), Some(DEFAULT_PAGE_SIZE), None, None))
                    .map_err(|e| format!("TIDAL favorite tracks failed: {e}"))?
            };
            {
                let mut state = self.state.lock().unwrap();
                for fav in &page.items {
                    state.favorite_ids.insert(fav.item.id);
                }
            }
            let next = next_page_token(offset, page.items.len(), page.total);
            let mapped = page
                .items
                .iter()
                .map(|fav| tidal_track_to_song(&fav.item, date_added))
                .collect();
            (mapped, next)
        } else {
            let uuid = parse_playlist_id(clean_id).ok_or("Invalid TIDAL playlist id")?;
            let page = {
                let client = self.client.lock().unwrap();
                block_on(client.playlist_tracks(uuid, Some(offset), Some(DEFAULT_PAGE_SIZE)))
                    .map_err(|e| format!("TIDAL playlist tracks failed: {e}"))?
            };
            let next = next_page_token(offset, page.items.len(), page.total);
            let mapped = page
                .items
                .iter()
                .map(|t| tidal_track_to_song(t, date_added))
                .collect();
            (mapped, next)
        };

        let resp = RequestedPlaylistSongsResponse {
            songs,
            next_page_token: next,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(LIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let raw_id = req
            .album
            .and_then(|a| a.album_id)
            .ok_or("Missing album id")?;
        let album_id = parse_album_id(&raw_id).ok_or("Invalid TIDAL album id")?;
        let cache_key = cache_keys::album_songs(album_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }
        self.ensure_catalog_auth();
        let offset = parse_offset(req.page_token.as_deref());
        let page = {
            let client = self.client.lock().unwrap();
            block_on(client.album_tracks(album_id, Some(offset), Some(DEFAULT_PAGE_SIZE)))
                .map_err(|e| format!("TIDAL album tracks failed: {e}"))?
        };
        let date_added = unix_timestamp().unwrap_or(0) as i64;
        let next = next_page_token(offset, page.items.len(), page.total);
        let resp = RequestedAlbumSongsResponse {
            songs: page
                .items
                .iter()
                .map(|t| tidal_track_to_song(t, date_added))
                .collect(),
            next_page_token: next,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(LIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let raw_id = req
            .artist
            .and_then(|a| a.artist_id)
            .ok_or("Missing artist id")?;
        let artist_id = parse_artist_id(&raw_id).ok_or("Invalid TIDAL artist id")?;
        let cache_key = cache_keys::artist_songs(artist_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }
        self.ensure_catalog_auth();
        let offset = parse_offset(req.page_token.as_deref());
        let date_added = unix_timestamp().unwrap_or(0) as i64;

        if let Some((token, country)) = self.active_token_and_country()
            && let Ok(top_tracks) =
                fetch_artist_top_tracks(&token, &country, artist_id, offset, DEFAULT_PAGE_SIZE)
            && !top_tracks.items.is_empty()
        {
            let next = next_page_token(offset, top_tracks.items.len(), top_tracks.total);
            let resp = RequestedArtistSongsResponse {
                songs: top_tracks
                    .items
                    .iter()
                    .map(|t| tidal_track_to_song(t, date_added))
                    .collect(),
                next_page_token: next,
            };
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ARTIST_CACHE_TTL_SECS));
            return Ok(resp);
        }

        let albums = {
            let client = self.client.lock().unwrap();
            block_on(client.artist_albums(artist_id, None, Some(offset), Some(5)))
                .map_err(|e| format!("TIDAL artist albums failed: {e}"))?
        };
        let mut songs = Vec::new();
        let client = self.client.lock().unwrap();
        for album in &albums.items {
            if let Ok(tracks) = block_on(client.album_tracks(album.id, Some(0), Some(15))) {
                for track in &tracks.items {
                    songs.push(tidal_track_to_song(track, date_added));
                }
            }
        }
        let next = next_page_token(offset, albums.items.len(), albums.total);
        let resp = RequestedArtistSongsResponse {
            songs,
            next_page_token: next,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(ARTIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    /// Generates TIDAL recommendations using diverse history or affinity analytics seeds.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let logged_in = self.active_token_and_country().is_some();
        let has_related = !req.related_songs.is_empty();
        let limit = resolve_recommendation_limit(req.limit);
        let opts = RecommendationOptions {
            exclude_song_ids: &req.exclude_song_ids,
            exclude_titles_artists: &req.exclude_titles_artists,
            limit,
        };
        let (cache_key, ttl_secs) = if has_related {
            (
                cache_keys::recommendations_history(
                    logged_in,
                    &history_fingerprint(&req.related_songs),
                ),
                RECOMMENDATIONS_HISTORY_TTL_SECS,
            )
        } else {
            (
                cache_keys::recommendations_explore(logged_in),
                RECOMMENDATIONS_EXPLORE_TTL_SECS,
            )
        };
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key)
        {
            let filtered =
                RecommendationCollector::filter_cached(cached.songs, &req.related_songs, &opts);
            if !filtered.is_empty() {
                return Ok(RequestedRecommendationsResponse { songs: filtered });
            }
        }

        self.ensure_catalog_auth();
        let date_added = unix_timestamp().unwrap_or(0) as i64;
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
        let mut collector = RecommendationCollector::from_request(seed_source, &opts);

        let mut seed_track_ids = self.resolve_seed_track_ids(seed_source, 5);
        if seed_track_ids.len() < 3 && !has_related {
            self.append_top_artist_seed_ids(&mut seed_track_ids, 5);
        }

        let per_seed_limit = u32::try_from(limit.min(15)).unwrap_or(15);
        for track_id in seed_track_ids {
            if collector.is_full() {
                break;
            }
            let recs = {
                let client = self.client.lock().unwrap();
                block_on(client.track_recommendations(track_id, Some(0), Some(per_seed_limit)))
            };
            match recs {
                Ok(page) => {
                    for track in &page.items {
                        collector.push_unique(tidal_track_to_song(track, date_added));
                    }
                }
                Err(err) => {
                    warn!("TIDAL track_recommendations failed for {track_id}: {err}");
                }
            }
        }

        let resp = RequestedRecommendationsResponse {
            songs: collector.into_songs(),
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ttl_secs));
        }
        Ok(resp)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        self.resolve_playback_details(req)
    }

    fn requested_cover_art(
        &self,
        req: RequestedCoverArtRequest,
    ) -> MoosyncResult<RequestedCoverArtResponse> {
        self.resolve_cover_art(req)
    }

    fn requested_lyrics(
        &self,
        req: RequestedLyricsRequest,
    ) -> MoosyncResult<RequestedLyricsResponse> {
        self.resolve_lyrics(req)
    }
}
