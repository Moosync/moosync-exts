//! Moosync `Provider` implementation delegating catalog/search/URL calls to the `bandcamp` crate.

use std::time::Duration;

use bandcamp::{Album as BcAlbum, ArtistDiscographyEntryType, SearchResultItem};
use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{Provider, duration_to_proto, system_time},
    cache::{INFINITE_CACHE_TTL, get_cache, set_cache_with_ttl},
    error,
    extensions_proto::timestamp_proto::google::protobuf::Timestamp,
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
        Song, SystemTimeRequest, requested_cover_art_request::Item as CoverItem,
    },
    warn,
};
use url::Url;

use crate::BandcampExtension;
use crate::cache_keys::{
    self, ARTIST_CACHE_TTL_SECS, COVER_ART_CACHE_TTL_SECS, LIST_CACHE_TTL_SECS,
    LYRICS_CACHE_TTL_SECS, RECOMMENDATIONS_CACHE_TTL_SECS, SEARCH_CACHE_TTL_SECS,
};
use crate::config::{cross_provider_metadata_enabled, fallback_playback_enabled};
use crate::discover::fetch_discover_items;
use crate::fan_api::{
    fetch_authenticated_tralbum, fetch_collection_items, fetch_following_bands,
    fetch_wishlist_items,
};
use crate::lyrics::fetch_track_lyrics;
use crate::mapper::{
    VIRTUAL_COLLECTION_ID, VIRTUAL_FOLLOWING_ID, VIRTUAL_WISHLIST_ID, art_id_url,
    bc_album_cover_high, bc_album_cover_low, bc_album_to_album, bc_artist_to_artist,
    bc_track_to_song, image_id_url, map_search_results, virtual_playlists,
};
use crate::matching::{
    MatchCandidate, TrackRef, parse_album_id, parse_artist_id, parse_track_id, select_best_match,
    strip_package_prefix,
};
use crate::pagination::{DEFAULT_PAGE_SIZE, paginate_slice};
use crate::recommendations::{
    MAX_RECOMMENDATIONS, RecommendationCollector, collect_artist_seeds, collect_genre_seeds,
};
use crate::url_parser::{BandcampQuery, classify_query};

const DEFAULT_DISCOVER_TAGS: &[&str] = &["electronic", "ambient", "indie-rock"];
const DEFAULT_STREAM_EXPIRY_SECS: i64 = 3600;
const MAX_ARTIST_DISCOGRAPHY_RELEASES: usize = 8;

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

impl BandcampExtension {
    fn current_unix_secs() -> i64 {
        system_time(SystemTimeRequest {})
            .map(|r| r.timestamp as i64)
            .unwrap_or(0)
    }

    fn fetch_tralbum(&self, band_id: u64, tralbum_type: char, tralbum_id: u64) -> MoosyncResult<BcAlbum> {
        let cookie = self.cookie.lock().unwrap().clone();
        if let Some(ref identity) = cookie
            && let Ok(album) =
                fetch_authenticated_tralbum(&self.client, identity, band_id, tralbum_type, tralbum_id)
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

    fn parse_stream_expiry(stream_url: &str) -> Option<Timestamp> {
        if let Ok(parsed) = Url::parse(stream_url)
            && let Some((_, exp_str)) = parsed
                .query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case("exp") || k.eq_ignore_ascii_case("expires"))
            && let Ok(exp) = exp_str.parse::<i64>()
        {
            return Some(Timestamp {
                seconds: exp,
                nanos: 0,
            });
        }
        let now = Self::current_unix_secs();
        if now > 0 {
            Some(Timestamp {
                seconds: now + DEFAULT_STREAM_EXPIRY_SECS,
                nanos: 0,
            })
        } else {
            None
        }
    }

    fn resolve_track_ref_for_song(&self, song: &Song) -> MoosyncResult<TrackRef> {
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

    fn find_matching_track_ref(&self, song: &Song) -> Option<TrackRef> {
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
                let key = format!("{}:{}:{}", track_ref.band_id, track_ref.tralbum_type, track_ref.track_id);
                candidates.push(MatchCandidate {
                    id: key.clone(),
                    title: track.name,
                    artist: track.band_name,
                });
                ref_map.push((key, track_ref));
            }
        }
        let best_id = select_best_match(title, artist, &candidates)?;
        ref_map.into_iter().find(|(k, _)| k == &best_id).map(|(_, r)| r)
    }

    fn fan_items_to_songs(&self, items: Vec<crate::fan_api::FanItem>, date_added: i64) -> Vec<Song> {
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

        let date_added = Self::current_unix_secs();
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
                    albums: Vec::new(),
                    artists: Vec::new(),
                    playlists: Vec::new(),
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
                    artists: Vec::new(),
                    playlists: Vec::new(),
                }
            }
            BandcampQuery::ArtistUrl(url) => {
                let artist = block_on(bandcamp::artist_from_url(&url))
                    .map_err(|e| format!("Bandcamp artist URL failed: {e}"))?;
                RequestedSearchResultResponse {
                    songs: Vec::new(),
                    albums: Vec::new(),
                    artists: vec![bc_artist_to_artist(&artist)],
                    playlists: Vec::new(),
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
        let date_added = Self::current_unix_secs();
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
        let Some(cookie) = self.cookie.lock().unwrap().clone() else {
            return Ok(RequestedPlaylistsResponse {
                playlists: Vec::new(),
            });
        };
        let Some(fan) = self.identity.lock().unwrap().clone() else {
            return Ok(RequestedPlaylistsResponse {
                playlists: Vec::new(),
            });
        };
        let cache_key = cache_keys::playlists(fan.fan_id);
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key)
        {
            return Ok(cached);
        }
        let collection_count = fetch_collection_items(&self.client, &cookie, fan.fan_id, None, 20)
            .map(|(items, _)| items.len())
            .unwrap_or(0);
        let wishlist_items = fetch_wishlist_items(&self.client, &cookie, fan.fan_id, None, 50)
            .map(|(items, _)| items)
            .unwrap_or_default();
        {
            let mut ids = self.wishlist_ids.lock().unwrap();
            ids.clear();
            for item in &wishlist_items {
                ids.insert(item.item_id);
            }
        }
        let following_count = fetch_following_bands(&self.client, &cookie, fan.fan_id, None, 20)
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
        let cookie = self
            .cookie
            .lock()
            .unwrap()
            .clone()
            .ok_or("Not logged in to Bandcamp")?;
        let fan = self
            .identity
            .lock()
            .unwrap()
            .clone()
            .ok_or("Not logged in to Bandcamp")?;
        let clean_id = strip_package_prefix(&req.id);
        let cache_key = cache_keys::playlist_songs(fan.fan_id, clean_id, req.page_token.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
            return Ok(cached);
        }
        let date_added = Self::current_unix_secs();
        let (songs, next_page_token) = match clean_id {
            VIRTUAL_COLLECTION_ID => {
                let (items, next) = fetch_collection_items(
                    &self.client,
                    &cookie,
                    fan.fan_id,
                    req.page_token.as_deref(),
                    10,
                )?;
                (self.fan_items_to_songs(items, date_added), next)
            }
            VIRTUAL_WISHLIST_ID => {
                let (items, next) = fetch_wishlist_items(
                    &self.client,
                    &cookie,
                    fan.fan_id,
                    req.page_token.as_deref(),
                    10,
                )?;
                {
                    let mut ids = self.wishlist_ids.lock().unwrap();
                    for item in &items {
                        ids.insert(item.item_id);
                    }
                }
                (self.fan_items_to_songs(items, date_added), next)
            }
            VIRTUAL_FOLLOWING_ID => {
                let (bands, next) = fetch_following_bands(
                    &self.client,
                    &cookie,
                    fan.fan_id,
                    req.page_token.as_deref(),
                    5,
                )?;
                let mut songs = Vec::new();
                for band in bands {
                    if let Ok(artist) = block_on(bandcamp::fetch_artist(band.band_id))
                        && let Some(entry) = artist.discography.first()
                    {
                        let tralbum_type = match entry.item_type {
                            ArtistDiscographyEntryType::Track => 't',
                            ArtistDiscographyEntryType::Album => 'a',
                        };
                        if let Ok(album) = self.fetch_tralbum(band.band_id, tralbum_type, entry.id) {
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
        let date_added = Self::current_unix_secs();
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
        let date_added = Self::current_unix_secs();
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

        let mut tags = collect_genre_seeds(3);
        if tags.is_empty() {
            tags = DEFAULT_DISCOVER_TAGS
                .iter()
                .map(|s| (*s).to_string())
                .collect();
        }
        let date_added = Self::current_unix_secs();
        let mut collector = RecommendationCollector::from_seeds(&req.related_songs, MAX_RECOMMENDATIONS);

        if let Ok(items) = fetch_discover_items(&self.client, &tags, 12) {
            for item in items {
                if collector.is_full() {
                    break;
                }
                let (Some(band_id), Some(item_id)) = (item.band_id, item.item_id) else {
                    continue;
                };
                let tralbum_type = if item.item_type.as_deref() == Some("t") {
                    't'
                } else {
                    'a'
                };
                if let Ok(album) = self.fetch_tralbum(band_id, tralbum_type, item_id)
                    && let Some(track) = album.tracks.iter().find(|t| t.is_streamable)
                {
                    collector.push_unique(bc_track_to_song(track, Some(&album), date_added));
                }
            }
        }

        if !collector.is_full() {
            for artist_name in collect_artist_seeds(3) {
                if collector.is_full() {
                    break;
                }
                if let Ok(results) = block_on(bandcamp::search(&artist_name)) {
                    for res in results {
                        if collector.is_full() {
                            break;
                        }
                        if let SearchResultItem::Track(t) = res {
                            let tralbum_type = if t.album_id.is_some() { 'a' } else { 't' };
                            let tralbum_id = t.album_id.unwrap_or(t.track_id);
                            if let Ok(album) = self.fetch_tralbum(t.band_id, tralbum_type, tralbum_id)
                                && let Some(track) = album.tracks.iter().find(|tr| tr.id == t.track_id)
                            {
                                collector.push_unique(bc_track_to_song(track, Some(&album), date_added));
                            }
                        }
                    }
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
            .and_then(parse_track_id)
            .map(|track_ref| track_ref.track_id.to_string());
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
        let online = Self::is_online();
        let offline_lookup_key = own_track_id
            .as_deref()
            .map(cache_keys::playback_offline)
            .unwrap_or_else(|| fallback_key.clone());

        if !online {
            return load_offline_playback(&offline_lookup_key)
                .ok_or_else(|| "Offline and no cached Bandcamp playback details found".into());
        }

        let is_own = own_track_id.is_some();
        let track_ref = match self.resolve_track_ref_for_song(&song) {
            Ok(r) => r,
            Err(_) if fallback_playback_enabled() => self
                .find_matching_track_ref(&song)
                .ok_or("No matching Bandcamp track found")?,
            Err(err) => return Err(err),
        };
        let track_offline_key = cache_keys::playback_offline(&track_ref.track_id.to_string());
        let album = match self.fetch_tralbum(
            track_ref.band_id,
            track_ref.tralbum_type,
            track_ref.tralbum_id,
        ) {
            Ok(album) => album,
            Err(err) => {
                if let Some(cached) = load_offline_playback(&track_offline_key)
                    .or_else(|| (!is_own).then(|| load_offline_playback(&fallback_key)).flatten())
                {
                    return Ok(cached);
                }
                return Err(err);
            }
        };
        let track = album
            .tracks
            .iter()
            .find(|t| t.id == track_ref.track_id)
            .or_else(|| album.tracks.first())
            .ok_or("Track not found in Bandcamp release")?;
        let stream_url = track
            .streaming_url
            .get("mp3-128")
            .or_else(|| track.streaming_url.values().next())
            .cloned()
            .ok_or("No playable stream URL available for this Bandcamp track")?;
        let duration_secs = track.duration.unwrap_or(0.0).max(0.0) as f64;
        let expires_at = Self::parse_stream_expiry(&stream_url);
        let resp = PlaybackDetailsRequestedResponse {
            url: stream_url,
            duration: Some(duration_to_proto(Duration::from_secs_f64(duration_secs))),
            decryption_key: None,
            expires_at,
            cache_key: Some(format!("bandcamp:{}", track.id)),
        };
        save_offline_playback(&cache_keys::playback_offline(&track.id.to_string()), &resp);
        if !is_own {
            save_offline_playback(&fallback_key, &resp);
        }
        Ok(resp)
    }

    fn requested_cover_art(
        &self,
        req: RequestedCoverArtRequest,
    ) -> MoosyncResult<RequestedCoverArtResponse> {
        let Some(item) = req.item else {
            return Ok(RequestedCoverArtResponse::default());
        };
        let cache_key = match &item {
            CoverItem::Song(song) => {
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
                cache_keys::cover_song(title, artist)
            }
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
                    if let Ok(track_ref) = self.resolve_track_ref_for_song(&song)
                        && let Ok(album) = self.fetch_tralbum(
                            track_ref.band_id,
                            track_ref.tralbum_type,
                            track_ref.tralbum_id,
                        )
                    {
                        if let Some(high) = bc_album_cover_high(&album) {
                            cover_urls.push(high);
                        }
                        if let Some(low) = bc_album_cover_low(&album) {
                            cover_urls.push(low);
                        }
                    } else if let Some(track_ref) = self.find_matching_track_ref(&song)
                        && let Ok(album) = self.fetch_tralbum(
                            track_ref.band_id,
                            track_ref.tralbum_type,
                            track_ref.tralbum_id,
                        )
                        && let Some(high) = bc_album_cover_high(&album)
                    {
                        cover_urls.push(high);
                    }
                }
            }
            CoverItem::Album(album) => {
                if let Some(id) = album.album_id.as_deref()
                    && let Some(album_ref) = parse_album_id(id)
                {
                    if let Ok(bc_album) = self.fetch_tralbum(album_ref.band_id, 'a', album_ref.album_id)
                        && let Some(high) = bc_album_cover_high(&bc_album)
                    {
                        cover_urls.push(high);
                    }
                } else if cross_provider_metadata_enabled() {
                    let query = format!(
                        "{} {}",
                        album.album_name.as_deref().unwrap_or(""),
                        album.album_artist.as_deref().unwrap_or("")
                    );
                    if let Ok(results) = block_on(bandcamp::search(query.trim())) {
                        for res in results {
                            if let SearchResultItem::Album(a) = res
                                && let Some(art_id) = a.image.get_image_id()
                            {
                                cover_urls.push(art_id_url(art_id, 10));
                                break;
                            }
                        }
                    }
                }
            }
            CoverItem::Artist(artist) => {
                if let Some(id) = artist.artist_id.as_deref()
                    && let Some(band_id) = parse_artist_id(id)
                {
                    if let Ok(bc_artist) = block_on(bandcamp::fetch_artist(band_id))
                        && let Some(img_id) = bc_artist.image.get_image_id()
                    {
                        cover_urls.push(image_id_url(img_id, 10));
                    }
                } else if cross_provider_metadata_enabled()
                    && let Some(name) = artist.artist_name.as_deref()
                    && let Ok(results) = block_on(bandcamp::search(name.trim()))
                {
                    for res in results {
                        if let SearchResultItem::Artist(a) = res
                            && let Some(img_id) = a.image.get_image_id()
                        {
                            cover_urls.push(image_id_url(img_id, 10));
                            break;
                        }
                    }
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
        let track_ref = match self.resolve_track_ref_for_song(&song) {
            Ok(r) => r,
            Err(_) => match self.find_matching_track_ref(&song) {
                Some(r) => r,
                None => return Ok(RequestedLyricsResponse { lyrics: None }),
            },
        };
        let cache_key = cache_keys::lyrics(&format!(
            "{}:{}:{}:{}",
            track_ref.band_id, track_ref.tralbum_type, track_ref.tralbum_id, track_ref.track_id
        ));
        if let Ok(Some(cached)) = get_cache::<RequestedLyricsResponse>(&cache_key) {
            return Ok(cached);
        }

        let identity = self.cookie.lock().unwrap().clone();
        let track_url = song.song.as_ref().and_then(|s| s.url.as_deref());
        let lyrics = match fetch_track_lyrics(
            &self.client,
            identity.as_deref(),
            track_ref.band_id,
            track_ref.tralbum_type,
            track_ref.tralbum_id,
            track_ref.track_id,
            track_url,
        ) {
            Ok(l) => l,
            Err(err) => {
                warn!("Bandcamp lyrics fetch failed: {err}");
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
