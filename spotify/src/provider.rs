use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{Provider, is_online, proto_to_duration},
    cache::{get_cache, set_cache, set_cache_with_ttl},
    types::{
        CustomRequest, CustomRequestResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, Playlist, RecommendationContext,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedRecommendationsRequest, RequestedRecommendationsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse, RequestedSongFromIdRequest,
        RequestedSongFromIdResponse, SearchResult, Song,
    },
    warn,
};

use crate::SpotifyExtension;
use crate::cache_keys::{
    self, RECOMMENDATIONS_EXPLORE_TTL_SECS, RECOMMENDATIONS_HISTORY_TTL_SECS,
};
use crate::errors::{OfficialApiError, SpotApiError};
use crate::matching::{
    TrackMatchCandidate, build_fallback_search_query, extract_own_track_id,
    select_best_fallback_match,
};
use crate::official_api::ApiClient;
use crate::pagination::{Pagination, parse_next_page_token};
use crate::recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds, history_fingerprint,
    interleave_lists, resolve_recommendation_limit,
};
use crate::url_parser::{self, ParsedSpotifyUrl, QueryKind};

const HOUR_SECS: u64 = 3600;
const SEARCH_CACHE_TTL_SECS: u64 = 7200;
const ARTIST_CACHE_TTL_SECS: u64 = 86400;

fn search_has_results(res: &SearchResult) -> bool {
    !res.songs.is_empty()
        || !res.albums.is_empty()
        || !res.artists.is_empty()
        || !res.playlists.is_empty()
}

impl SpotifyExtension {
    fn fetch_with_fallback<I, T>(
        &self,
        input: I,
        official: impl FnOnce(&ApiClient, I) -> Result<T, OfficialApiError>,
        fallback: impl FnOnce(I) -> Result<T, SpotApiError>,
    ) -> MoosyncResult<T>
    where
        I: Clone,
    {
        if self.is_logged_in() {
            let api_res = {
                let guard = self.api_client.lock().unwrap();
                guard.as_ref().map(|client| official(client, input.clone()))
            };
            if let Some(Ok(value)) = api_res {
                return Ok(value);
            }
        }
        Ok(fallback(input)?)
    }

    fn fetch_non_empty_with_fallback<I, T>(
        &self,
        input: I,
        is_non_empty: impl Fn(&T) -> bool,
        official: impl FnOnce(&ApiClient, I) -> Result<T, OfficialApiError>,
        fallback: impl FnOnce(I) -> Result<T, SpotApiError>,
    ) -> MoosyncResult<T>
    where
        I: Clone,
    {
        if self.is_logged_in() {
            let api_res = {
                let guard = self.api_client.lock().unwrap();
                guard.as_ref().map(|client| official(client, input.clone()))
            };
            match api_res {
                Some(Ok(value)) if is_non_empty(&value) => return Ok(value),
                Some(Ok(empty)) => return Ok(fallback(input).unwrap_or(empty)),
                _ => {}
            }
        }
        Ok(fallback(input)?)
    }

    fn resolve_spotify_url(
        &self,
        parsed: ParsedSpotifyUrl,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let target = match parsed {
            ParsedSpotifyUrl::ShortLink(short_url) => {
                let resolved_url = match block_on(self.spotapi.resolve_short_link(&short_url)) {
                    Ok(url) => url,
                    Err(e) => {
                        warn!("Failed to resolve Spotify short link '{short_url}': {e}");
                        return Ok(RequestedSearchResultResponse::default());
                    }
                };
                match url_parser::classify_query(&resolved_url) {
                    QueryKind::Spotify(ParsedSpotifyUrl::ShortLink(_)) => {
                        return Ok(RequestedSearchResultResponse::default());
                    }
                    QueryKind::Spotify(inner) => inner,
                    _ => return Ok(RequestedSearchResultResponse::default()),
                }
            }
            other => other,
        };

        let mut res = RequestedSearchResultResponse::default();
        match target {
            ParsedSpotifyUrl::Track(id) => match self.fetch_with_fallback(
                id,
                |c, id| block_on(c.song_from_id(id)),
                |id| block_on(self.spotapi.song_from_id(id)),
            ) {
                Ok(song) => res.songs.push(song),
                Err(e) => warn!("Failed to resolve Spotify track URL: {e}"),
            },
            ParsedSpotifyUrl::Album(id) => match self.fetch_with_fallback(
                id,
                |c, id| block_on(c.album_from_id(id)),
                |id| block_on(self.spotapi.album_from_id(id)),
            ) {
                Ok(album) => res.albums.push(album),
                Err(e) => warn!("Failed to resolve Spotify album URL: {e}"),
            },
            ParsedSpotifyUrl::Artist(id) => match self.fetch_with_fallback(
                id,
                |c, id| block_on(c.artist_from_id(id)),
                |id| block_on(self.spotapi.artist_from_id(id)),
            ) {
                Ok(artist) => res.artists.push(artist),
                Err(e) => warn!("Failed to resolve Spotify artist URL: {e}"),
            },
            ParsedSpotifyUrl::Playlist(id) => match self.fetch_with_fallback(
                id,
                |c, id| block_on(c.playlist_from_id(id)),
                |id| block_on(self.spotapi.playlist_from_id(id)),
            ) {
                Ok(playlist) => res.playlists.push(playlist),
                Err(e) => warn!("Failed to resolve Spotify playlist URL: {e}"),
            },
            ParsedSpotifyUrl::ShortLink(_) => {}
        }
        Ok(res)
    }
    /// Combines Official API and SpotApi recommendations for logged-in users with graceful fallback.
    fn generate_recommendations(
        &self,
        logged_in: bool,
        is_autoplay: bool,
        seeds: &[Song],
        opts: &RecommendationOptions<'_>,
    ) -> MoosyncResult<Vec<Song>> {
        if !logged_in {
            return Ok(block_on(self.spotapi.get_recommendations_for_songs(seeds, opts))?);
        }

        let official_res = {
            let guard = self.api_client.lock().unwrap();
            guard
                .as_ref()
                .map(|client| block_on(client.get_recommendations_for_songs(seeds, opts)))
        };
        let spotapi_res = if seeds.is_empty() {
            Ok(Vec::new())
        } else {
            block_on(self.spotapi.get_recommendations_for_songs(seeds, opts))
        };

        match (official_res, spotapi_res) {
            (Some(Ok(official)), Ok(spotapi)) => {
                let blended = if is_autoplay {
                    interleave_lists(spotapi, official)
                } else {
                    interleave_lists(official, spotapi)
                };
                Ok(RecommendationCollector::filter_cached(blended, seeds, opts))
            }
            (Some(Ok(official)), Err(err)) => {
                warn!("SpotApi discovery blend failed, using Official API tracks: {err}");
                Ok(official)
            }
            (Some(Err(official_err)), Ok(spotapi)) if !spotapi.is_empty() => {
                warn!(
                    "Spotify Official API recommendations failed, using SpotApi tracks: {official_err}"
                );
                Ok(spotapi)
            }
            (Some(Err(official_err)), Err(spotapi_err)) => {
                warn!("Spotify Official API recommendations failed: {official_err}");
                Err(spotapi_err.into())
            }
            (None, Err(spotapi_err)) => Err(spotapi_err.into()),
            (Some(Err(official_err)), Ok(_)) => Err(official_err.into()),
            (None, Ok(spotapi)) => Ok(spotapi),
        }
    }
}

impl Provider for SpotifyExtension {
    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.unwrap();
        let album_id = album.album_id.as_deref().unwrap_or_default();
        let cache_key = cache_keys::album_songs(album_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let pagination = parse_next_page_token(req.page_token);
        let (songs, next_page) = self.fetch_with_fallback(
            (album, pagination),
            |client, (album, pagination)| block_on(client.get_album_content(album, pagination)),
            |(album, pagination)| block_on(self.spotapi.get_album_content(album, pagination)),
        )?;

        let response = RequestedAlbumSongsResponse {
            songs,
            next_page_token: next_page.try_into().ok(),
        };
        let _ = set_cache(&cache_key, &response);
        Ok(response)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let cache_key = cache_keys::playlist_songs(&req.id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let playlist = Playlist {
            playlist_id: Some(req.id),
            ..Default::default()
        };
        let pagination = parse_next_page_token(req.page_token);
        let (songs, next_page) = self.fetch_with_fallback(
            (playlist, pagination),
            |client, (playlist, pagination)| {
                block_on(client.get_playlist_content(playlist, pagination))
            },
            |(playlist, pagination)| {
                block_on(self.spotapi.get_playlist_content(playlist, pagination))
            },
        )?;

        let response = RequestedPlaylistSongsResponse {
            songs,
            next_page_token: next_page.try_into().ok(),
        };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(HOUR_SECS));
        Ok(response)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.unwrap();
        let cache_key = cache_keys::artist_songs_for_artist(
            artist.artist_id.as_deref(),
            artist.artist_name.as_deref(),
            req.page_token.as_deref(),
        );
        if let Some(key) = cache_key.as_deref()
            && let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(key)
        {
            return Ok(cached);
        }

        let pagination = parse_next_page_token(req.page_token);
        let (songs, next_page) = self.fetch_with_fallback(
            (artist, pagination),
            |client, (artist, pagination)| block_on(client.get_artist_content(artist, pagination)),
            |(artist, pagination)| block_on(self.spotapi.get_artist_content(artist, pagination)),
        )?;

        let response = RequestedArtistSongsResponse {
            songs,
            next_page_token: next_page.try_into().ok(),
        };
        if let Some(key) = cache_key.as_deref() {
            let _ = set_cache_with_ttl(key, &response, Some(ARTIST_CACHE_TTL_SECS));
        }
        Ok(response)
    }

    fn requested_playlists(
        &self,
        _: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        if !self.is_logged_in() {
            return Err("Not logged in".into());
        }

        let cache_key = cache_keys::user_playlists();
        if let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key) {
            return Ok(cached);
        }

        let api_client = self.api_client.lock().unwrap();
        let Some(client) = api_client.as_ref() else {
            return Err("Not logged in".into());
        };

        let mut all_playlists = Vec::new();
        let mut pagination = Pagination::default();
        loop {
            let (mut playlists, next_page) = block_on(client.fetch_user_playlists(pagination))?;
            let fetched_count = playlists.len();
            all_playlists.append(&mut playlists);
            if fetched_count == 0 || fetched_count < next_page.limit as usize {
                break;
            }
            pagination = next_page;
        }

        let response = RequestedPlaylistsResponse {
            playlists: all_playlists,
        };
        let _ = set_cache_with_ttl(&cache_key, &response, Some(HOUR_SECS));
        Ok(response)
    }

    fn requested_song_from_id(
        &self,
        req: RequestedSongFromIdRequest,
    ) -> MoosyncResult<RequestedSongFromIdResponse> {
        let cache_key = cache_keys::song(&req.id);
        if let Ok(Some(cached)) = get_cache::<Song>(&cache_key) {
            return Ok(RequestedSongFromIdResponse { song: Some(cached) });
        }

        let song = self.fetch_with_fallback(
            req.id,
            |client, id| block_on(client.song_from_id(id)),
            |id| block_on(self.spotapi.song_from_id(id)),
        )?;
        let _ = set_cache(&cache_key, &song);
        Ok(RequestedSongFromIdResponse { song: Some(song) })
    }

    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let term = req.query.trim().to_string();
        if term.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let query_kind = url_parser::classify_query(&term);
        if matches!(
            query_kind,
            QueryKind::ForeignUrl | QueryKind::UnsupportedSpotifyUrl
        ) {
            return Ok(RequestedSearchResultResponse::default());
        }

        let cache_key = cache_keys::search(&term);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        if let QueryKind::Spotify(parsed) = query_kind {
            let response = self.resolve_spotify_url(parsed)?;
            if !response.songs.is_empty()
                || !response.albums.is_empty()
                || !response.artists.is_empty()
                || !response.playlists.is_empty()
            {
                let _ = set_cache_with_ttl(&cache_key, &response, Some(SEARCH_CACHE_TTL_SECS));
            }
            return Ok(response);
        }

        let results = self.fetch_non_empty_with_fallback(
            term,
            search_has_results,
            |client, query| block_on(client.search(query)),
            |query| block_on(self.spotapi.search(query)),
        )?;
        let response = RequestedSearchResultResponse {
            songs: results.songs,
            albums: results.albums,
            artists: results.artists,
            playlists: results.playlists,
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

    /// Generates Spotify recommendations, blending Official API and SpotApi when logged in.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let logged_in = self.is_logged_in();
        let has_related_songs = !req.related_songs.is_empty();
        let is_autoplay = req.context == Some(RecommendationContext::Autoplay as i32);
        let limit = resolve_recommendation_limit(req.limit);
        let opts = RecommendationOptions {
            exclude_song_ids: &req.exclude_song_ids,
            exclude_titles_artists: &req.exclude_titles_artists,
            limit,
        };
        let (cache_key, ttl_secs) = if has_related_songs {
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

        let analytics_seeds = if has_related_songs {
            Vec::new()
        } else {
            build_analytics_seeds()
        };
        let seeds: &[Song] = if has_related_songs {
            &req.related_songs
        } else {
            &analytics_seeds
        };

        let songs = self.generate_recommendations(logged_in, is_autoplay, seeds, &opts)?;
        let response = RequestedRecommendationsResponse { songs };
        if !response.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &response, Some(ttl_secs));
        }
        Ok(response)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        if !self.is_soloist_ready(false) {
            return Err(
                "Spotify playback unavailable (requires Premium and active Soloist daemon)".into(),
            );
        }

        let song = req.song.ok_or("Missing song")?;
        let inner = song.song.ok_or("Missing song details")?;
        if let Some(track_id) = extract_own_track_id(
            inner.id.as_deref(),
            inner.extension.as_deref(),
            inner.url.as_deref(),
        ) {
            return Ok(PlaybackDetailsRequestedResponse {
                url: format!("spotify:track:{track_id}"),
                duration: inner.duration,
                decryption_key: None,
                expires_at: None,
                cache_key: Some(format!("spotify:{track_id}")),
                widevine: None,
            });
        }

        let artists: Vec<&str> = song
            .artists
            .iter()
            .filter_map(|artist| artist.artist_name.as_deref())
            .collect();
        let query = build_fallback_search_query(inner.title.as_deref(), &artists)
            .ok_or("Cannot resolve non-Spotify song without title")?;

        let cache_key = cache_keys::fallback_playback(&query);
        if let Ok(Some(cached)) = get_cache::<PlaybackDetailsRequestedResponse>(&cache_key)
            && !cached.url.is_empty()
        {
            return Ok(cached);
        }

        if !is_online() {
            return Err("Offline and no cached Spotify fallback playback found".into());
        }

        let songs = self.fetch_non_empty_with_fallback(
            query,
            |list: &Vec<Song>| !list.is_empty(),
            |client, q| block_on(client.search_tracks(q, 10)),
            |q| block_on(self.spotapi.search(q)).map(|r| r.songs),
        )?;

        let mut candidates = Vec::with_capacity(songs.len());
        let mut matched_durations = Vec::with_capacity(songs.len());
        for candidate_song in &songs {
            let Some(cand_inner) = candidate_song.song.as_ref() else {
                continue;
            };
            let Some(track_id) = extract_own_track_id(
                cand_inner.id.as_deref(),
                cand_inner.extension.as_deref(),
                cand_inner.url.as_deref(),
            ) else {
                continue;
            };
            let Some(title) = cand_inner.title.clone() else {
                continue;
            };
            let artist = candidate_song
                .artists
                .iter()
                .filter_map(|a| a.artist_name.as_deref())
                .collect::<Vec<_>>()
                .join(", ");
            let album = candidate_song
                .album
                .as_ref()
                .and_then(|a| a.album_name.clone());
            let duration_ms = cand_inner
                .duration
                .as_ref()
                .map(|d| proto_to_duration(d).as_millis() as u64);
            matched_durations.push((track_id.clone(), cand_inner.duration.clone()));
            candidates.push(TrackMatchCandidate {
                id: track_id,
                title,
                artist,
                album,
                duration_ms,
            });
        }

        let matched_id = select_best_fallback_match(
            inner.title.as_deref().unwrap_or_default(),
            &artists,
            song.album.as_ref().and_then(|a| a.album_name.as_deref()),
            inner.duration.as_ref().map(|d| d.seconds),
            &candidates,
        )
        .ok_or("No matching Spotify track found")?;

        let duration = matched_durations
            .into_iter()
            .find(|(id, _)| id == &matched_id)
            .and_then(|(_, dur)| dur)
            .or(inner.duration);

        let resp = PlaybackDetailsRequestedResponse {
            url: format!("spotify:track:{matched_id}"),
            duration,
            decryption_key: None,
            expires_at: None,
            cache_key: Some(format!("spotify:{matched_id}")),
            widevine: None,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, None);
        Ok(resp)
    }

    fn custom_request(&self, _: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        Err("Not implemented".into())
    }
}
