use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::Provider,
    cache::{get_cache, set_cache, set_cache_with_ttl},
    types::{
        CustomRequest, CustomRequestResponse, Playlist, RequestedAlbumSongsRequest,
        RequestedAlbumSongsResponse, RequestedArtistSongsRequest, RequestedArtistSongsResponse,
        RequestedPlaylistSongsRequest, RequestedPlaylistSongsResponse, RequestedPlaylistsRequest,
        RequestedPlaylistsResponse, RequestedRecommendationsRequest,
        RequestedRecommendationsResponse, RequestedSearchResultRequest,
        RequestedSearchResultResponse, RequestedSongFromIdRequest, RequestedSongFromIdResponse,
        SearchResult, Song,
    },
    warn,
};

use crate::SpotifyExtension;
use crate::cache_keys;
use crate::errors::{OfficialApiError, SpotApiError};
use crate::official_api::ApiClient;
use crate::pagination::{Pagination, parse_next_page_token};
use crate::recommendations::{build_analytics_seeds, history_fingerprint};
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

    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let has_related_songs = !req.related_songs.is_empty();
        let cache_key = if has_related_songs {
            cache_keys::recommendations_for_history(&history_fingerprint(&req.related_songs))
        } else {
            cache_keys::recommendations()
        };
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key)
        {
            return Ok(cached);
        }

        // Only query Moosync listening history / analytics when no related_songs were passed.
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

        let songs = self.fetch_non_empty_with_fallback(
            seeds,
            |list: &Vec<Song>| !list.is_empty(),
            |client, seeds| block_on(client.get_recommendations_for_songs(seeds)),
            |seeds| block_on(self.spotapi.get_recommendations_for_songs(seeds)),
        )?;
        let response = RequestedRecommendationsResponse { songs };
        if !response.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &response, Some(HOUR_SECS));
        }
        Ok(response)
    }

    fn custom_request(&self, _: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        Err("Not implemented".into())
    }
}
