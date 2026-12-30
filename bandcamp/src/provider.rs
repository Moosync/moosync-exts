//! Moosync `Provider` implementation delegating catalog/search/URL calls to the `bandcamp` crate.

use bandcamp::{Album as BcAlbum, ArtistDiscographyEntryType, SearchResultItem};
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

use crate::BandcampExtension;
use crate::cache_keys::{
    self, ARTIST_CACHE_TTL_SECS, LIST_CACHE_TTL_SECS, RECOMMENDATIONS_EXPLORE_TTL_SECS,
    RECOMMENDATIONS_HISTORY_TTL_SECS, SEARCH_CACHE_TTL_SECS,
};
use crate::discover::fetch_discover_items;
use crate::fan_api::{
    FanItem, fetch_authenticated_tralbum, fetch_collection_items, fetch_following_bands,
    fetch_tralbums_batch, fetch_wishlist_items,
};
use crate::mapper::{
    VIRTUAL_COLLECTION_ID, VIRTUAL_FOLLOWING_ID, VIRTUAL_WISHLIST_ID, bc_album_to_album,
    bc_artist_to_artist, bc_track_to_song, map_search_results, virtual_playlists,
};
use crate::matching::{
    MatchCandidate, TrackRef, parse_album_id, parse_artist_id, parse_track_id, select_best_match,
    strip_package_prefix,
};
use crate::pagination::{DEFAULT_PAGE_SIZE, paginate_slice};
use crate::recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds, collect_artist_seeds,
    collect_genre_seeds, discover_tralbum_type, extract_artist_names_from_songs,
    extract_genre_tags_from_songs, history_fingerprint, resolve_recommendation_limit,
};
use crate::url_parser::{BandcampQuery, classify_query};

const DEFAULT_DISCOVER_TAGS: &[&str] = &["electronic", "ambient", "indie-rock"];
const MAX_ARTIST_DISCOGRAPHY_RELEASES: usize = 8;

impl BandcampExtension {
    pub(crate) fn fetch_tralbum(
        &self,
        band_id: u64,
        tralbum_type: char,
        tralbum_id: u64,
    ) -> MoosyncResult<BcAlbum> {
        let cookie = self.state.lock().unwrap().cookie.clone();
        if let Some(ref identity) = cookie
            && let Ok(album) =
                fetch_authenticated_tralbum(identity, band_id, tralbum_type, tralbum_id)
        {
            return Ok(album);
        }
        let result = if tralbum_type == 't' {
            block_on(bandcamp::fetch_track(band_id, tralbum_id))
        } else {
            block_on(bandcamp::fetch_album(band_id, tralbum_id))
        };
        result.map_err(|e| format!("Bandcamp tralbum fetch failed: {e}").into())
    }

    pub(crate) fn resolve_track_ref_for_song(&self, song: &Song) -> MoosyncResult<TrackRef> {
        let inner = song.song.as_ref().ok_or("Missing inner song")?;
        if let Some(raw_id) = inner.id.as_deref()
            && let Some(track_ref) = parse_track_id(raw_id)
        {
            return Ok(track_ref);
        }
        if let Some(url) = inner.url.as_deref()
            && matches!(classify_query(url), BandcampQuery::TrackUrl(_))
        {
            let album = block_on(bandcamp::track_from_url(url))
                .map_err(|e| format!("Failed to resolve Bandcamp track URL: {e}"))?;
            let track_id = album.tracks.first().map(|t| t.id).unwrap_or(album.id);
            return Ok(TrackRef {
                band_id: album.band.id,
                tralbum_type: 't',
                tralbum_id: album.id,
                track_id,
            });
        }
        Err("Song does not belong to Bandcamp".into())
    }

    pub(crate) fn find_matching_track_ref(&self, song: &Song) -> Option<TrackRef> {
        let title = song.song.as_ref()?.title.as_deref()?.trim();
        if title.is_empty() {
            return None;
        }
        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or("");
        let query = format!("{title} {artist}");
        let items = block_on(bandcamp::search(query.trim())).ok()?;
        let mut candidates = Vec::new();
        let mut ref_map = Vec::new();
        for item in items {
            if let SearchResultItem::Track(track) = item {
                let tralbum_type = if track.album_id.is_some() { 'a' } else { 't' };
                let tralbum_id = track.album_id.unwrap_or(track.track_id);
                let track_ref = TrackRef {
                    band_id: track.band_id,
                    tralbum_type,
                    tralbum_id,
                    track_id: track.track_id,
                };
                let key = format!(
                    "{}:{}:{}",
                    track_ref.band_id, track_ref.tralbum_type, track_ref.track_id
                );
                candidates.push(MatchCandidate {
                    id: key.clone(),
                    title: track.name,
                    artist: track.band_name,
                });
                ref_map.push((key, track_ref));
            }
        }
        let best_id = select_best_match(title, artist, &candidates)?;
        ref_map
            .into_iter()
            .find(|(k, _)| k == &best_id)
            .map(|(_, r)| r)
    }

    fn fan_items_to_songs(&self, items: Vec<FanItem>, date_added: i64) -> Vec<Song> {
        let mut songs = Vec::new();
        for item in items.into_iter().take(15) {
            let tralbum_type = if item.item_type.as_deref() == Some("track") {
                't'
            } else {
                'a'
            };
            if let Ok(album) = self.fetch_tralbum(item.band_id, tralbum_type, item.item_id) {
                for track in &album.tracks {
                    songs.push(bc_track_to_song(track, Some(&album), date_added));
                }
            }
        }
        songs
    }
    /// Resolves genre tag and artist seeds for history-seeded or Explore recommendations.
    fn resolve_recommendation_seeds(
        has_related: bool,
        related_songs: &[Song],
        analytics_seeds: &[Song],
    ) -> (Vec<String>, Vec<String>) {
        if has_related {
            return (
                extract_genre_tags_from_songs(related_songs, 3),
                extract_artist_names_from_songs(related_songs, 3),
            );
        }
        let mut tags = collect_genre_seeds(3);
        for tag in extract_genre_tags_from_songs(analytics_seeds, 3) {
            if tags.len() >= 3 {
                break;
            }
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        let mut artists = extract_artist_names_from_songs(analytics_seeds, 3);
        for artist in collect_artist_seeds(3) {
            if artists.len() >= 3 {
                break;
            }
            if !artists.iter().any(|existing| existing.eq_ignore_ascii_case(&artist)) {
                artists.push(artist);
            }
        }
        if tags.is_empty() {
            tags = DEFAULT_DISCOVER_TAGS
                .iter()
                .map(|s| (*s).to_string())
                .collect();
        }
        (tags, artists)
    }

    /// Collects Bandcamp Discover recommendations using batched tralbum fetches.
    fn populate_discover_recommendations(
        &self,
        cookie: Option<&str>,
        tags: &[String],
        date_added: i64,
        collector: &mut RecommendationCollector,
    ) {
        if tags.is_empty() || collector.is_full() {
            return;
        }
        let items = match fetch_discover_items(tags, 12) {
            Ok(items) => items,
            Err(err) => {
                warn!("Bandcamp Discover fetch failed for tags {tags:?}: {err}");
                return;
            }
        };
        let targets: Vec<(u64, char, u64)> = items
            .into_iter()
            .filter_map(|item| {
                let band_id = item.band_id?;
                let item_id = item.item_id?;
                let tralbum_type = discover_tralbum_type(item.item_type.as_deref());
                Some((band_id, tralbum_type, item_id))
            })
            .collect();
        for album in fetch_tralbums_batch(cookie, &targets).into_iter().flatten() {
            if collector.is_full() {
                break;
            }
            if let Some(track) = album.tracks.iter().find(|t| t.is_streamable) {
                collector.push_unique(bc_track_to_song(track, Some(&album), date_added));
            }
        }
    }

    /// Supplements recommendations by searching seed artist names and batch-fetching their tralbums.
    fn populate_artist_recommendations(
        &self,
        cookie: Option<&str>,
        artists: &[String],
        date_added: i64,
        collector: &mut RecommendationCollector,
    ) {
        if artists.is_empty() || collector.is_full() {
            return;
        }
        let mut candidates: Vec<((u64, char, u64), u64)> = Vec::new();
        for artist_name in artists {
            if candidates.len() >= 12 {
                break;
            }
            let results = match block_on(bandcamp::search(artist_name)) {
                Ok(results) => results,
                Err(err) => {
                    warn!("Bandcamp recommendation artist search failed for '{artist_name}': {err}");
                    continue;
                }
            };
            let mut added_for_artist = 0usize;
            for res in results {
                if added_for_artist >= 4 || candidates.len() >= 12 {
                    break;
                }
                if let SearchResultItem::Track(t) = res {
                    let tralbum_type = if t.album_id.is_some() { 'a' } else { 't' };
                    let tralbum_id = t.album_id.unwrap_or(t.track_id);
                    let target = (t.band_id, tralbum_type, tralbum_id);
                    if !candidates.iter().any(|(_, tid)| *tid == t.track_id) {
                        candidates.push((target, t.track_id));
                        added_for_artist += 1;
                    }
                }
            }
        }
        let targets: Vec<(u64, char, u64)> = candidates.iter().map(|(target, _)| *target).collect();
        for (album_opt, (_, track_id)) in fetch_tralbums_batch(cookie, &targets)
            .into_iter()
            .zip(candidates.into_iter())
        {
            if collector.is_full() {
                break;
            }
            if let Some(album) = album_opt
                && let Some(track) = album
                    .tracks
                    .iter()
                    .find(|tr| tr.id == track_id && tr.is_streamable)
                    .or_else(|| album.tracks.iter().find(|tr| tr.is_streamable))
            {
                collector.push_unique(bc_track_to_song(track, Some(&album), date_added));
            }
        }
    }
}

impl Provider for BandcampExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let query_kind = classify_query(query);
        if matches!(query_kind, BandcampQuery::ForeignUrl) {
            return Ok(RequestedSearchResultResponse::default());
        }

        let cache_key = cache_keys::search(query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let date_added = unix_timestamp().unwrap_or(0) as i64;
        let response = match query_kind {
            BandcampQuery::TrackUrl(url) => {
                let album = block_on(bandcamp::track_from_url(&url))
                    .map_err(|e| format!("Bandcamp track URL failed: {e}"))?;
                let songs = album
                    .tracks
                    .iter()
                    .map(|t| bc_track_to_song(t, Some(&album), date_added))
                    .collect();
                RequestedSearchResultResponse {
                    songs,
                    ..Default::default()
                }
            }
            BandcampQuery::AlbumUrl(url) => {
                let album = block_on(bandcamp::album_from_url(&url))
                    .map_err(|e| format!("Bandcamp album URL failed: {e}"))?;
                let songs = album
                    .tracks
                    .iter()
                    .map(|t| bc_track_to_song(t, Some(&album), date_added))
                    .collect();
                RequestedSearchResultResponse {
                    songs,
                    albums: vec![bc_album_to_album(&album)],
                    ..Default::default()
                }
            }
            BandcampQuery::ArtistUrl(url) => {
                let artist = block_on(bandcamp::artist_from_url(&url))
                    .map_err(|e| format!("Bandcamp artist URL failed: {e}"))?;
                RequestedSearchResultResponse {
                    artists: vec![bc_artist_to_artist(&artist)],
                    ..Default::default()
                }
            }
            BandcampQuery::FanUrl(_) | BandcampQuery::ForeignUrl => {
                RequestedSearchResultResponse::default()
            }
            BandcampQuery::SearchTerm => {
                info!("Bandcamp search: {query}");
                let items = block_on(bandcamp::search(query))
                    .map_err(|e| format!("Bandcamp search failed: {e}"))?;
                let (songs, albums, artists) = map_search_results(items, date_added);
                RequestedSearchResultResponse {
                    songs,
                    albums,
                    artists,
                    playlists: Vec::new(),
                }
            }
        };

        if !response.songs.is_empty()
            || !response.albums.is_empty()
            || !response.artists.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &response, Some(SEARCH_CACHE_TTL_SECS));
        }
        Ok(response)
    }

    fn requested_song_from_id(
        &self,
        req: RequestedSongFromIdRequest,
    ) -> MoosyncResult<RequestedSongFromIdResponse> {
        let Some(track_ref) = parse_track_id(&req.id) else {
            return Ok(RequestedSongFromIdResponse { song: None });
        };
        let cache_key = cache_keys::song(&req.id);
        if let Ok(Some(cached)) = get_cache::<Song>(&cache_key) {
            return Ok(RequestedSongFromIdResponse { song: Some(cached) });
        }
        let album = self.fetch_tralbum(
            track_ref.band_id,
            track_ref.tralbum_type,
            track_ref.tralbum_id,
        )?;
        let date_added = unix_timestamp().unwrap_or(0) as i64;
        let song = album
            .tracks
            .iter()
            .find(|t| t.id == track_ref.track_id)
            .or_else(|| album.tracks.first())
            .map(|t| bc_track_to_song(t, Some(&album), date_added));
        if let Some(ref s) = song {
            let _ = set_cache_with_ttl(&cache_key, s, Some(LIST_CACHE_TTL_SECS));
        }
        Ok(RequestedSongFromIdResponse { song })
    }

    fn get_remote_url(&self, req: GetRemoteUrlRequest) -> MoosyncResult<GetRemoteUrlResponse> {
        let song = req.song.ok_or("Missing song")?;
        if let Some(url) = song
            .song
            .as_ref()
            .and_then(|s| s.url.as_deref())
            .filter(|u| !u.is_empty())
        {
            return Ok(GetRemoteUrlResponse {
                url: url.to_string(),
            });
        }
        let track_ref = self.resolve_track_ref_for_song(&song)?;
        let album = self.fetch_tralbum(
            track_ref.band_id,
            track_ref.tralbum_type,
            track_ref.tralbum_id,
        )?;
        Ok(GetRemoteUrlResponse { url: album.url })
    }

    fn requested_playlists(
        &self,
        req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let (cookie, fan) = {
            let state = self.state.lock().unwrap();
            let (Some(cookie), Some(fan)) = (state.cookie.clone(), state.identity.clone()) else {
                return Ok(RequestedPlaylistsResponse {
                    playlists: Vec::new(),
                });
            };
            (cookie, fan)
        };
        let cache_key = cache_keys::playlists(fan.fan_id);
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key)
        {
            return Ok(cached);
        }
        let collection_count = fetch_collection_items(&cookie, fan.fan_id, None, 20)
            .map(|(items, _)| items.len())
            .unwrap_or(0);
        let wishlist_items = fetch_wishlist_items(&cookie, fan.fan_id, None, 50)
            .map(|(items, _)| items)
            .unwrap_or_default();
        {
            let mut state = self.state.lock().unwrap();
            state.wishlist_ids.clear();
            for item in &wishlist_items {
                state.wishlist_ids.insert(item.item_id);
            }
        }
        let following_count = fetch_following_bands(&cookie, fan.fan_id, None, 20)
            .map(|(items, _)| items.len())
            .unwrap_or(0);

        let resp = RequestedPlaylistsResponse {
            playlists: virtual_playlists(collection_count, wishlist_items.len(), following_count),
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(LIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let (cookie, fan) = {
            let state = self.state.lock().unwrap();
            let cookie = state.cookie.clone().ok_or("Not logged in to Bandcamp")?;
            let fan = state.identity.clone().ok_or("Not logged in to Bandcamp")?;
            (cookie, fan)
        };
        let clean_id = strip_package_prefix(&req.id);
        let cache_key = cache_keys::playlist_songs(fan.fan_id, clean_id, req.page_token.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
            return Ok(cached);
        }
        let date_added = unix_timestamp().unwrap_or(0) as i64;
        let (songs, next_page_token) = match clean_id {
            VIRTUAL_COLLECTION_ID => {
                let (items, next) =
                    fetch_collection_items(&cookie, fan.fan_id, req.page_token.as_deref(), 10)?;
                (self.fan_items_to_songs(items, date_added), next)
            }
            VIRTUAL_WISHLIST_ID => {
                let (items, next) =
                    fetch_wishlist_items(&cookie, fan.fan_id, req.page_token.as_deref(), 10)?;
                {
                    let mut state = self.state.lock().unwrap();
                    for item in &items {
                        state.wishlist_ids.insert(item.item_id);
                    }
                }
                (self.fan_items_to_songs(items, date_added), next)
            }
            VIRTUAL_FOLLOWING_ID => {
                let (bands, next) =
                    fetch_following_bands(&cookie, fan.fan_id, req.page_token.as_deref(), 5)?;
                let mut songs = Vec::new();
                for band in bands {
                    if let Ok(artist) = block_on(bandcamp::fetch_artist(band.band_id))
                        && let Some(entry) = artist.discography.first()
                    {
                        let tralbum_type = match entry.item_type {
                            ArtistDiscographyEntryType::Track => 't',
                            ArtistDiscographyEntryType::Album => 'a',
                        };
                        if let Ok(album) = self.fetch_tralbum(band.band_id, tralbum_type, entry.id)
                        {
                            for track in album.tracks.iter().take(3) {
                                songs.push(bc_track_to_song(track, Some(&album), date_added));
                            }
                        }
                    }
                }
                (songs, next)
            }
            _ => return Err(format!("Unknown Bandcamp playlist id: {clean_id}").into()),
        };

        let resp = RequestedPlaylistSongsResponse {
            songs,
            next_page_token,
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
        let album_ref = parse_album_id(&raw_id).ok_or("Invalid Bandcamp album id")?;
        let cache_key = cache_keys::album_songs(&raw_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }
        let album = self.fetch_tralbum(album_ref.band_id, 'a', album_ref.album_id)?;
        let date_added = unix_timestamp().unwrap_or(0) as i64;
        let all_songs: Vec<Song> = album
            .tracks
            .iter()
            .map(|t| bc_track_to_song(t, Some(&album), date_added))
            .collect();
        let (songs, next_page_token) =
            paginate_slice(all_songs, req.page_token.as_deref(), DEFAULT_PAGE_SIZE);
        let resp = RequestedAlbumSongsResponse {
            songs,
            next_page_token,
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
        let band_id = parse_artist_id(&raw_id).ok_or("Invalid Bandcamp artist id")?;
        let cache_key = cache_keys::artist_songs(&raw_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }
        let artist = block_on(bandcamp::fetch_artist(band_id))
            .map_err(|e| format!("Bandcamp artist fetch failed: {e}"))?;
        let date_added = unix_timestamp().unwrap_or(0) as i64;
        let mut all_songs = Vec::new();
        for entry in artist
            .discography
            .iter()
            .take(MAX_ARTIST_DISCOGRAPHY_RELEASES)
        {
            let tralbum_type = match entry.item_type {
                ArtistDiscographyEntryType::Track => 't',
                ArtistDiscographyEntryType::Album => 'a',
            };
            if let Ok(album) = self.fetch_tralbum(band_id, tralbum_type, entry.id) {
                for track in &album.tracks {
                    all_songs.push(bc_track_to_song(track, Some(&album), date_added));
                }
            }
        }
        let (songs, next_page_token) =
            paginate_slice(all_songs, req.page_token.as_deref(), DEFAULT_PAGE_SIZE);
        let resp = RequestedArtistSongsResponse {
            songs,
            next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(ARTIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    /// Generates Bandcamp recommendations seeded from related songs or affinity analytics.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let cookie = self.state.lock().unwrap().cookie.clone();
        let logged_in = cookie.is_some();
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

        let (tags, artists) = Self::resolve_recommendation_seeds(
            has_related,
            &req.related_songs,
            &analytics_seeds,
        );

        if has_related {
            self.populate_discover_recommendations(cookie.as_deref(), &tags, date_added, &mut collector);
            self.populate_artist_recommendations(cookie.as_deref(), &artists, date_added, &mut collector);
            if !collector.is_full() && tags.is_empty() {
                let fallback_tags: Vec<String> = DEFAULT_DISCOVER_TAGS
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect();
                self.populate_discover_recommendations(
                    cookie.as_deref(),
                    &fallback_tags,
                    date_added,
                    &mut collector,
                );
            }
        } else {
            self.populate_discover_recommendations(
                cookie.as_deref(),
                &tags,
                date_added,
                &mut collector,
            );
            if !collector.is_full() {
                self.populate_artist_recommendations(
                    cookie.as_deref(),
                    &artists,
                    date_added,
                    &mut collector,
                );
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
