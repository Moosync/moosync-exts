//! Moosync `Provider` implementation delegating to `tidalrs::TidalClient` (v1 API).

use std::time::Duration;

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{Provider, duration_to_proto, get_network_status, system_time},
    cache::{INFINITE_CACHE_TTL, get_cache, set_cache_with_ttl},
    error,
    extensions_proto::timestamp_proto::google::protobuf::Timestamp,
    info,
    types::{
        GetNetworkStatusRequest, GetRemoteUrlRequest, GetRemoteUrlResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, RequestedAlbumSongsRequest,
        RequestedAlbumSongsResponse, RequestedArtistSongsRequest, RequestedArtistSongsResponse,
        RequestedCoverArtRequest, RequestedCoverArtResponse, RequestedLyricsRequest,
        RequestedLyricsResponse, RequestedPlaylistSongsRequest, RequestedPlaylistSongsResponse,
        RequestedPlaylistsRequest, RequestedPlaylistsResponse, RequestedRecommendationsRequest,
        RequestedRecommendationsResponse, RequestedSearchResultRequest,
        RequestedSearchResultResponse, RequestedSongFromIdRequest, RequestedSongFromIdResponse,
        Song, SystemTimeRequest, requested_cover_art_request::Item as CoverItem,
    },
    warn,
};
use tidalrs::{AudioQuality, SearchQuery};

use crate::TidalExtension;
use crate::cache_keys::{
    self, ARTIST_CACHE_TTL_SECS, COVER_ART_CACHE_TTL_SECS, LIST_CACHE_TTL_SECS,
    LYRICS_CACHE_TTL_SECS, RECOMMENDATIONS_CACHE_TTL_SECS, SEARCH_CACHE_TTL_SECS,
};
use crate::config::{
    audio_quality_label, cross_provider_metadata_enabled, fallback_playback_enabled,
    load_audio_quality,
};
use crate::extra_api::{fetch_artist_top_tracks, fetch_favorite_playlists};
use crate::lyrics::fetch_track_lyrics;
use crate::mapper::{
    VIRTUAL_FAVORITE_TRACKS_ID, image_uuid_url, tidal_album_to_album, tidal_artist_to_artist,
    tidal_playlist_to_playlist, tidal_track_to_song, virtual_favorite_tracks_playlist,
};
use crate::matching::{
    MatchCandidate, parse_album_id, parse_artist_id, parse_playlist_id, parse_track_id,
    select_best_match, strip_package_prefix,
};
use crate::pagination::{DEFAULT_PAGE_SIZE, next_page_token, parse_offset};
use crate::recommendations::{
    MAX_RECOMMENDATIONS, RecommendationCollector, collect_top_artist_names,
};
use crate::url_parser::{TidalQuery, TidalTarget, classify_query};

const PLAYBACK_EXPIRY_SECS: i64 = 1800;
const DASH_MIME_TYPE: &str = "application/dash+xml";
const BTS_MIME_TYPE: &str = "application/vnd.tidal.bts";

fn quality_fallback_chain(preferred: AudioQuality) -> &'static [AudioQuality] {
    match preferred {
        AudioQuality::HiResLossless => &[
            AudioQuality::HiResLossless,
            AudioQuality::Lossless,
            AudioQuality::High,
            AudioQuality::Low,
        ],
        AudioQuality::Lossless => &[AudioQuality::Lossless, AudioQuality::High, AudioQuality::Low],
        AudioQuality::High => &[AudioQuality::High, AudioQuality::Low],
        AudioQuality::Low => &[AudioQuality::Low],
    }
}

fn is_online() -> bool {
    match get_network_status(GetNetworkStatusRequest {}) {
        Ok(resp) => resp.is_online,
        Err(err) => {
            error!("Failed to query network status: {err:?}");
            true
        }
    }
}

fn save_offline_playback(key: &str, resp: &PlaybackDetailsRequestedResponse) {
    let offline = PlaybackDetailsRequestedResponse {
        url: resp.url.clone(),
        duration: resp.duration.clone(),
        decryption_key: None,
        expires_at: None,
        cache_key: resp.cache_key.clone(),
    };
    if let Err(err) = set_cache_with_ttl(key, &offline, Some(INFINITE_CACHE_TTL)) {
        error!("Failed to save offline playback cache for {key}: {err:?}");
    }
}

fn load_offline_playback(key: &str) -> Option<PlaybackDetailsRequestedResponse> {
    get_cache::<PlaybackDetailsRequestedResponse>(key)
        .ok()
        .flatten()
        .filter(|r| !r.url.is_empty())
}

impl TidalExtension {
    fn current_unix_secs() -> i64 {
        system_time(SystemTimeRequest {})
            .map(|r| r.timestamp as i64)
            .unwrap_or(0)
    }

    fn active_token_and_country(&self) -> Option<(String, String)> {
        let session = self.session.lock().unwrap().clone()?;
        let cc = session
            .country_code
            .unwrap_or_else(|| "US".to_string());
        Some((session.access_token, cc))
    }

    fn find_matching_track_id(&self, song: &Song) -> Option<u64> {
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

    fn resolve_track_id_for_song(&self, song: &Song) -> MoosyncResult<u64> {
        let inner = song.song.as_ref().ok_or("Missing inner song")?;
        if let Some(raw_id) = inner.id.as_deref()
            && let Some(id) = parse_track_id(raw_id)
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
        let date_added = Self::current_unix_secs();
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
        let song = tidal_track_to_song(&track, Self::current_unix_secs());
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
            let favs = block_on(client.favorite_tracks(Some(0), Some(50), None, None))
                .ok();
            let count = favs.as_ref().map(|f| f.total).unwrap_or(0);
            if let Some(fav_page) = favs {
                let mut fav_ids = self.favorite_ids.lock().unwrap();
                fav_ids.clear();
                for fav in fav_page.items {
                    fav_ids.insert(fav.item.id);
                }
            }
            (lists.items, count)
        };

        let mut playlists = vec![virtual_favorite_tracks_playlist(fav_count)];
        for pl in &user_lists {
            playlists.push(tidal_playlist_to_playlist(pl));
        }

        let country = session
            .country_code
            .unwrap_or_else(|| "US".to_string());
        if let Ok(fav_playlists) = fetch_favorite_playlists(
            &self.http_client,
            &session.access_token,
            &country,
            user_id,
            50,
        ) {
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
        let date_added = Self::current_unix_secs();

        let (songs, next) = if clean_id == VIRTUAL_FAVORITE_TRACKS_ID {
            let page = {
                let client = self.client.lock().unwrap();
                block_on(client.favorite_tracks(Some(offset), Some(DEFAULT_PAGE_SIZE), None, None))
                    .map_err(|e| format!("TIDAL favorite tracks failed: {e}"))?
            };
            {
                let mut fav_ids = self.favorite_ids.lock().unwrap();
                for fav in &page.items {
                    fav_ids.insert(fav.item.id);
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
        let date_added = Self::current_unix_secs();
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
        let date_added = Self::current_unix_secs();

        if let Some((token, country)) = self.active_token_and_country()
            && let Ok(top_tracks) = fetch_artist_top_tracks(
                &self.http_client,
                &token,
                &country,
                artist_id,
                offset,
                DEFAULT_PAGE_SIZE,
            )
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

    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let cache_key = cache_keys::recommendations();
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key)
        {
            return Ok(cached);
        }
        self.ensure_catalog_auth();
        let date_added = Self::current_unix_secs();
        let mut collector =
            RecommendationCollector::from_seeds(&req.related_songs, MAX_RECOMMENDATIONS);

        let mut seed_track_ids = Vec::new();
        for song in req.related_songs.iter().take(5) {
            if let Ok(id) = self.resolve_track_id_for_song(song) {
                seed_track_ids.push(id);
            } else if let Some(id) = self.find_matching_track_id(song) {
                seed_track_ids.push(id);
            }
        }
        if seed_track_ids.is_empty() {
            for artist_name in collect_top_artist_names(3) {
                let search_res = {
                    let client = self.client.lock().unwrap();
                    block_on(client.search(SearchQuery::new(&artist_name))).ok()
                };
                if let Some(res) = search_res
                    && let Some(first_track) = res.tracks.items.first()
                {
                    seed_track_ids.push(first_track.id);
                }
            }
        }

        for track_id in seed_track_ids {
            if collector.is_full() {
                break;
            }
            let recs = {
                let client = self.client.lock().unwrap();
                block_on(client.track_recommendations(track_id, Some(0), Some(15))).ok()
            };
            if let Some(page) = recs {
                for track in &page.items {
                    collector.push_unique(tidal_track_to_song(track, date_added));
                }
            }
        }

        let resp = RequestedRecommendationsResponse {
            songs: collector.into_songs(),
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(RECOMMENDATIONS_CACHE_TTL_SECS));
        }
        Ok(resp)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("Missing song")?;
        let own_track_id = song
            .song
            .as_ref()
            .and_then(|s| s.id.as_deref())
            .and_then(parse_track_id);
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
        let fallback_key = cache_keys::fallback_playback(title, artist);
        let offline_lookup_key = own_track_id
            .map(cache_keys::playback_offline)
            .unwrap_or_else(|| fallback_key.clone());

        if !is_online() {
            return load_offline_playback(&offline_lookup_key)
                .ok_or_else(|| "Offline and no cached TIDAL playback details found".into());
        }

        if self.session.lock().unwrap().is_none() {
            return Err("Not logged in to TIDAL".into());
        }

        let is_own = own_track_id.is_some();
        let track_id = match self.resolve_track_id_for_song(&song) {
            Ok(id) => id,
            Err(_) if fallback_playback_enabled() => self
                .find_matching_track_id(&song)
                .ok_or("No matching TIDAL track found")?,
            Err(err) => return Err(err),
        };
        let track_offline_key = cache_keys::playback_offline(track_id);
        let duration = {
            let client = self.client.lock().unwrap();
            block_on(client.track(track_id))
                .ok()
                .map(|t| Duration::from_secs(u64::from(t.duration)))
                .unwrap_or_default()
        };
        let preferred_quality = load_audio_quality();
        let expires_at = Some(Timestamp {
            seconds: Self::current_unix_secs() + PLAYBACK_EXPIRY_SECS,
            nanos: 0,
        });

        for &quality in quality_fallback_chain(preferred_quality) {
            if quality == AudioQuality::HiResLossless {
                let dash_res = {
                    let client = self.client.lock().unwrap();
                    block_on(client.track_dash_playback_info(track_id, quality))
                };
                if let Ok(info) = dash_res
                    && info.manifest_mime_type.eq_ignore_ascii_case(DASH_MIME_TYPE)
                    && !info.manifest.trim().is_empty()
                {
                    let resp = PlaybackDetailsRequestedResponse {
                        url: format!("data:application/dash+xml;base64,{}", info.manifest.trim()),
                        duration: Some(duration_to_proto(duration)),
                        decryption_key: None,
                        expires_at,
                        cache_key: Some(format!("tidal:{track_id}:{}", audio_quality_label(quality))),
                    };
                    save_offline_playback(&track_offline_key, &resp);
                    if !is_own {
                        save_offline_playback(&fallback_key, &resp);
                    }
                    return Ok(resp);
                }
                continue;
            }

            let bts_res = {
                let client = self.client.lock().unwrap();
                block_on(client.track_dash_playback_info(track_id, quality))
            };
            if let Ok(info) = bts_res {
                if info.manifest_mime_type.eq_ignore_ascii_case(BTS_MIME_TYPE)
                    && let Ok(raw) = info.unpack_manifest()
                    && let Ok(bts) = serde_json::from_str::<tidalrs::BtsManifest>(&raw)
                    && let Some(url) = bts.urls.first().filter(|u| !u.trim().is_empty())
                {
                    let resp = PlaybackDetailsRequestedResponse {
                        url: url.trim().to_string(),
                        duration: Some(duration_to_proto(duration)),
                        decryption_key: None,
                        expires_at,
                        cache_key: Some(format!("tidal:{track_id}:{}", audio_quality_label(quality))),
                    };
                    save_offline_playback(&track_offline_key, &resp);
                    if !is_own {
                        save_offline_playback(&fallback_key, &resp);
                    }
                    return Ok(resp);
                }
                if info.manifest_mime_type.eq_ignore_ascii_case(DASH_MIME_TYPE)
                    && !info.manifest.trim().is_empty()
                {
                    let resp = PlaybackDetailsRequestedResponse {
                        url: format!("data:application/dash+xml;base64,{}", info.manifest.trim()),
                        duration: Some(duration_to_proto(duration)),
                        decryption_key: None,
                        expires_at,
                        cache_key: Some(format!("tidal:{track_id}:{}", audio_quality_label(quality))),
                    };
                    save_offline_playback(&track_offline_key, &resp);
                    if !is_own {
                        save_offline_playback(&fallback_key, &resp);
                    }
                    return Ok(resp);
                }
            }
        }

        if let Some(cached) = load_offline_playback(&track_offline_key)
            .or_else(|| (!is_own).then(|| load_offline_playback(&fallback_key)).flatten())
        {
            return Ok(cached);
        }
        Err("No playable stream manifest returned by TIDAL".into())
    }

    fn requested_cover_art(
        &self,
        req: RequestedCoverArtRequest,
    ) -> MoosyncResult<RequestedCoverArtResponse> {
        let Some(item) = req.item else {
            return Ok(RequestedCoverArtResponse::default());
        };
        let cache_key = match &item {
            CoverItem::Song(song) => cache_keys::cover_song(
                song.song
                    .as_ref()
                    .and_then(|s| s.title.as_deref())
                    .unwrap_or(""),
                song.artists
                    .first()
                    .and_then(|a| a.artist_name.as_deref())
                    .unwrap_or(""),
            ),
            CoverItem::Album(album) => cache_keys::cover_album(
                album.album_name.as_deref().unwrap_or(""),
                album.album_artist.as_deref().unwrap_or(""),
            ),
            CoverItem::Artist(artist) => {
                cache_keys::cover_artist(artist.artist_name.as_deref().unwrap_or(""))
            }
        };
        if let Ok(Some(cached)) = get_cache::<RequestedCoverArtResponse>(&cache_key) {
            return Ok(cached);
        }
        if !self.attempted_covers.lock().unwrap().insert(cache_key.clone()) {
            return Ok(RequestedCoverArtResponse::default());
        }
        self.ensure_catalog_auth();

        let mut cover_urls = Vec::new();
        match item {
            CoverItem::Song(song) => {
                let is_own = song
                    .song
                    .as_ref()
                    .and_then(|s| s.id.as_deref())
                    .and_then(parse_track_id)
                    .is_some();
                if is_own || cross_provider_metadata_enabled() {
                    let track_id = self
                        .resolve_track_id_for_song(&song)
                        .ok()
                        .or_else(|| self.find_matching_track_id(&song));
                    if let Some(id) = track_id
                        && let Ok(track) = {
                            let client = self.client.lock().unwrap();
                            block_on(client.track(id))
                        }
                        && let Some(cover) = track.album.cover.as_deref()
                    {
                        cover_urls.push(image_uuid_url(cover, 1280, 1280));
                        cover_urls.push(image_uuid_url(cover, 640, 640));
                    }
                }
            }
            CoverItem::Album(album) => {
                if let Some(id) = album.album_id.as_deref().and_then(parse_album_id) {
                    if let Ok(tidal_album) = {
                        let client = self.client.lock().unwrap();
                        block_on(client.album(id))
                    } && let Some(url) = tidal_album.cover_url(1280, 1280)
                    {
                        cover_urls.push(url);
                    }
                } else if cross_provider_metadata_enabled() {
                    let query = format!(
                        "{} {}",
                        album.album_name.as_deref().unwrap_or(""),
                        album.album_artist.as_deref().unwrap_or("")
                    );
                    if let Ok(res) = {
                        let client = self.client.lock().unwrap();
                        block_on(client.search(SearchQuery::new(query.trim())))
                    } && let Some(first) = res.albums.items.first()
                        && let Some(url) = first.cover_url(1280, 1280)
                    {
                        cover_urls.push(url);
                    }
                }
            }
            CoverItem::Artist(artist) => {
                if let Some(id) = artist.artist_id.as_deref().and_then(parse_artist_id) {
                    if let Ok(tidal_artist) = {
                        let client = self.client.lock().unwrap();
                        block_on(client.artist(id))
                    } && let Some(url) = tidal_artist.picture_url(750, 750)
                    {
                        cover_urls.push(url);
                    }
                } else if cross_provider_metadata_enabled()
                    && let Some(name) = artist.artist_name.as_deref()
                    && let Ok(res) = {
                        let client = self.client.lock().unwrap();
                        block_on(client.search(SearchQuery::new(name.trim())))
                    }
                    && let Some(first) = res.artists.items.first()
                    && let Some(url) = first.picture_url(750, 750)
                {
                    cover_urls.push(url);
                }
            }
        }

        let resp = RequestedCoverArtResponse { cover_urls };
        if !resp.cover_urls.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(COVER_ART_CACHE_TTL_SECS));
        }
        Ok(resp)
    }

    fn requested_lyrics(
        &self,
        req: RequestedLyricsRequest,
    ) -> MoosyncResult<RequestedLyricsResponse> {
        let Some(song) = req.song else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let is_own = song
            .song
            .as_ref()
            .and_then(|s| s.id.as_deref())
            .and_then(parse_track_id)
            .is_some();
        if !is_own && !cross_provider_metadata_enabled() {
            return Ok(RequestedLyricsResponse { lyrics: None });
        }
        let Some((token, country)) = self.active_token_and_country() else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let Some(track_id) = self
            .resolve_track_id_for_song(&song)
            .ok()
            .or_else(|| self.find_matching_track_id(&song))
        else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };
        let cache_key = cache_keys::lyrics(track_id);
        if let Ok(Some(cached)) = get_cache::<RequestedLyricsResponse>(&cache_key) {
            return Ok(cached);
        }
        let lyrics = match fetch_track_lyrics(&self.http_client, &token, &country, track_id) {
            Ok(l) => l,
            Err(err) => {
                warn!("TIDAL lyrics fetch failed: {err}");
                None
            }
        };
        let resp = RequestedLyricsResponse { lyrics };
        if resp.lyrics.is_some() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(LYRICS_CACHE_TTL_SECS));
        }
        Ok(resp)
    }
}
