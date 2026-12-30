//! Koel Moosync extension entrypoint for library browsing, scrobbling, and recommendations.

use std::collections::HashSet;
use std::sync::Mutex;

use cache_keys::{RECOMMENDATIONS_EXPLORE_TTL_SECS, RECOMMENDATIONS_HISTORY_TTL_SECS};
use moosync_edk::{
    MoosyncResult,
    api::{
        self, Accounts, Provider, from_proto_struct, get_cache, is_online, set_cache,
        set_cache_with_ttl, text_input_pref, unix_timestamp,
    },
    error,
    handler::register_extension,
    impl_default_traits, info,
    serde_json::Value,
    types::{
        CustomRequest, CustomRequestResponse, PerformAccountLoginRequest,
        PerformAccountLoginResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, RegisterUserPreferenceRequest,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedRecommendationsRequest, RequestedRecommendationsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse, ScrobbleRequest, Song,
    },
    warn,
};
use recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds,
    extract_owned_koel_entity_id, extract_owned_koel_song_id, history_fingerprint,
    interleave_groups, resolve_recommendation_limit, sample_diverse_seeds,
};

mod cache_keys;
mod error;
mod koel;
mod pagination;
mod recommendations;
mod url_parser;
mod utils;

const MAX_RECOMMENDATION_SEEDS: usize = 4;

pub struct KoelExtension {
    pub inner: Mutex<koel::KoelClient>,
}

impl Default for KoelExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl KoelExtension {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(koel::KoelClient::new()),
        }
    }

    /// Resolves candidate Koel tracks for a single seed via owned artist ID or search expansion.
    fn collect_songs_for_seed(
        inner: &mut koel::KoelClient,
        seed: &Song,
        searched_queries: &mut HashSet<String>,
        fetched_artists: &mut HashSet<String>,
        fetched_albums: &mut HashSet<String>,
    ) -> Vec<Song> {
        if let Some(artist) = seed.artists.first()
            && let Some(artist_id) = extract_owned_koel_entity_id(
                artist.artist_id.as_deref(),
                artist.extension.as_deref(),
            )
            && fetched_artists.insert(artist_id.clone())
        {
            match inner.get_songs_by_artist_id(&artist_id, None) {
                Ok(resp) => return resp.songs,
                Err(err) => warn!("Koel artist songs fetch failed for {artist_id}: {err}"),
            }
        }

        let artist_name = seed
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown artist"));
        let title = seed
            .song
            .as_ref()
            .and_then(|s| s.title.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let Some(query) = artist_name.or(title) else {
            return Vec::new();
        };
        if !searched_queries.insert(query.to_lowercase()) {
            return Vec::new();
        }

        let search_res = match inner.search(query.to_string()) {
            Ok(res) => res,
            Err(err) => {
                warn!("Koel recommendation seed search failed for '{query}': {err}");
                return Vec::new();
            }
        };
        let mut seed_songs = search_res.songs;

        if let Some(artist_id) = search_res
            .artists
            .first()
            .and_then(|a| a.artist_id.as_deref())
            .map(str::trim)
            .filter(|id| !id.is_empty())
            && fetched_artists.insert(artist_id.to_string())
        {
            match inner.get_songs_by_artist_id(artist_id, None) {
                Ok(resp) => seed_songs.extend(resp.songs),
                Err(err) => warn!("Koel artist expansion failed for {artist_id}: {err}"),
            }
        }

        if let Some(album_id) = search_res
            .albums
            .first()
            .and_then(|a| a.album_id.as_deref())
            .map(str::trim)
            .filter(|id| !id.is_empty())
            && fetched_albums.insert(album_id.to_string())
        {
            match inner.get_songs_by_album_id(album_id, None) {
                Ok(resp) => seed_songs.extend(resp.songs),
                Err(err) => warn!("Koel album expansion failed for {album_id}: {err}"),
            }
        }

        seed_songs
    }

    /// Resolves seed tracks/artists in Koel via owned IDs or `GET /api/search`, interleaving groups.
    fn collect_seed_recommendations(
        inner: &mut koel::KoelClient,
        seed_source: &[Song],
        collector: &mut RecommendationCollector,
    ) {
        let mut searched_queries = HashSet::new();
        let mut fetched_artists = HashSet::new();
        let mut fetched_albums = HashSet::new();
        let mut groups: Vec<Vec<Song>> = Vec::new();

        for seed in sample_diverse_seeds(seed_source, MAX_RECOMMENDATION_SEEDS) {
            let seed_songs = Self::collect_songs_for_seed(
                inner,
                seed,
                &mut searched_queries,
                &mut fetched_artists,
                &mut fetched_albums,
            );
            if !seed_songs.is_empty() {
                groups.push(seed_songs);
            }
        }

        collector.extend_unique(interleave_groups(groups));
    }
}

impl Provider for KoelExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let mut inner = self.inner.lock().unwrap();
        let query_kind = url_parser::classify_query(query, inner.koel_url());
        if matches!(
            query_kind,
            url_parser::KoelQuery::ForeignUrl | url_parser::KoelQuery::UnsupportedKoelUrl
        ) {
            return Ok(RequestedSearchResultResponse::default());
        }

        let cache_key = cache_keys::search(inner.koel_url(), query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let resp = match query_kind {
            url_parser::KoelQuery::Song(id) => RequestedSearchResultResponse {
                songs: inner.get_song_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            url_parser::KoelQuery::Album(id) => RequestedSearchResultResponse {
                albums: inner.get_album_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            url_parser::KoelQuery::Artist(id) => RequestedSearchResultResponse {
                artists: inner.get_artist_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            url_parser::KoelQuery::Playlist(id) => RequestedSearchResultResponse {
                playlists: inner.get_playlist_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            _ => {
                let res = inner.search(query.to_string())?;
                RequestedSearchResultResponse {
                    songs: res.songs,
                    playlists: res.playlists,
                    artists: res.artists,
                    albums: res.albums,
                }
            }
        };
        if !resp.songs.is_empty()
            || !resp.albums.is_empty()
            || !resp.artists.is_empty()
            || !resp.playlists.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(7200));
        }
        Ok(resp)
    }

    fn requested_playlists(
        &self,
        _: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let mut inner = self.inner.lock().unwrap();
        if !inner.is_logged_in() {
            return Err("Not logged in".into());
        }

        let cache_key = cache_keys::user_playlists(inner.koel_url());
        if let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key) {
            return Ok(cached);
        }

        let playlists = inner.get_playlists()?;
        let resp = RequestedPlaylistsResponse { playlists };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(3600));
        Ok(resp)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let id = req.id.replace("app.moosync.koel:", "");
        let mut inner = self.inner.lock().unwrap();
        let cache_key = cache_keys::playlist_songs(inner.koel_url(), &id, req.page_token.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
            return Ok(cached);
        }

        let res = inner.get_playlist_content(&id, req.page_token, req.refresh)?;
        let resp = RequestedPlaylistSongsResponse {
            songs: res.songs,
            next_page_token: res.next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(3600));
        Ok(resp)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.ok_or("No artist provided")?;
        let artist_id = artist
            .artist_id
            .as_deref()
            .map(|id| id.strip_prefix("app.moosync.koel:").unwrap_or(id).trim())
            .filter(|id| !id.is_empty());
        let cache_id = artist_id
            .or(artist.artist_name.as_deref())
            .ok_or("Artist not found")?;
        let mut inner = self.inner.lock().unwrap();
        let cache_key =
            cache_keys::artist_songs(inner.koel_url(), cache_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let res = if let Some(id) = artist_id {
            inner.get_songs_by_artist_id(id, req.page_token)?
        } else {
            let artist_name = artist.artist_name.ok_or("Artist not found")?;
            inner.get_songs_by_artist_name(&artist_name, req.page_token)?
        };
        let resp = RequestedArtistSongsResponse {
            songs: res.songs,
            next_page_token: res.next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(86400));
        Ok(resp)
    }

    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.ok_or("No album provided")?;
        let album_id = album
            .album_id
            .as_deref()
            .map(|id| id.strip_prefix("app.moosync.koel:").unwrap_or(id).trim())
            .filter(|id| !id.is_empty());
        let cache_id = album_id
            .or(album.album_name.as_deref())
            .ok_or("Album not found")?;
        let mut inner = self.inner.lock().unwrap();
        let cache_key =
            cache_keys::album_songs(inner.koel_url(), cache_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let res = if let Some(id) = album_id {
            inner.get_songs_by_album_id(id, req.page_token)?
        } else {
            let album_name = album.album_name.ok_or("Album not found")?;
            inner.get_songs_by_album_name(&album_name, req.page_token)?
        };
        let resp = RequestedAlbumSongsResponse {
            songs: res.songs,
            next_page_token: res.next_page_token,
        };
        let _ = set_cache(&cache_key, &resp);
        Ok(resp)
    }

    /// Records play interaction and best-effort Last.fm scrobble strictly for Koel-owned songs.
    fn scrobble(&self, req: ScrobbleRequest) -> MoosyncResult<()> {
        let Some(song) = req.song else {
            return Ok(());
        };
        let Some(inner_song) = song.song.as_ref() else {
            return Ok(());
        };
        let Some(track_id) = extract_owned_koel_song_id(
            inner_song.id.as_deref(),
            inner_song.extension.as_deref(),
            inner_song.playback_url.as_ref().map(|p| p.url.as_str()),
        ) else {
            return Ok(());
        };

        let inner = self.inner.lock().unwrap();
        if !inner.is_logged_in() {
            return Ok(());
        }
        let timestamp = unix_timestamp().unwrap_or(0);
        inner.scrobble(&track_id, timestamp)?;
        Ok(())
    }

    /// Generates Koel recommendations from seed search/artist/album expansion, overview, and library fallback.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let mut inner = self.inner.lock().unwrap();
        if !inner.is_logged_in() {
            return Err("Not logged in".into());
        }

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
                    inner.koel_url(),
                    &history_fingerprint(&req.related_songs),
                ),
                RECOMMENDATIONS_HISTORY_TTL_SECS,
            )
        } else {
            (
                cache_keys::recommendations_explore(inner.koel_url()),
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
        Self::collect_seed_recommendations(&mut inner, seed_source, &mut collector);

        if !collector.is_full() {
            match inner.get_overview_songs() {
                Ok(overview_songs) => collector.extend_unique(overview_songs),
                Err(err) => {
                    warn!("Koel /api/overview unavailable, falling back to /api/songs: {err}");
                }
            }
        }

        if !collector.is_full() {
            match inner.get_all_songs(None) {
                Ok(page) => collector.extend_unique(page.songs),
                Err(err) => {
                    warn!("Koel /api/songs fallback failed: {err}");
                }
            }
        }

        let response = RequestedRecommendationsResponse {
            songs: collector.into_songs(),
        };
        if !response.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &response, Some(ttl_secs));
        }
        Ok(response)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("No song provided")?;
        let inner = song.song.ok_or("No inner song provided")?;
        let track_id = extract_owned_koel_song_id(
            inner.id.as_deref(),
            inner.extension.as_deref(),
            inner.playback_url.as_ref().map(|p| p.url.as_str()),
        )
        .ok_or("Not a Koel song")?;
        let online = is_online();

        let (koel_url, resolved) = {
            let client = self.inner.lock().unwrap();
            (
                client.koel_url().to_string(),
                client.handle_custom_request(track_id.clone()),
            )
        };
        let offline_key = cache_keys::playback_offline(&koel_url, &track_id);

        match resolved {
            Ok(stream_url) => {
                let resp = PlaybackDetailsRequestedResponse {
                    url: stream_url,
                    duration: inner.duration,
                    decryption_key: None,
                    cache_key: Some(format!("koel:{track_id}")),
                    expires_at: None,
                    widevine: None,
                };
                if let Err(err) = set_cache_with_ttl(&offline_key, &resp, None) {
                    error!(
                        "Failed to save offline playback cache for {}: {:?}",
                        track_id, err
                    );
                }
                Ok(resp)
            }
            Err(err) => {
                if let Ok(Some(cached)) =
                    get_cache::<PlaybackDetailsRequestedResponse>(&offline_key)
                    && !cached.url.is_empty()
                {
                    return Ok(cached);
                }
                if !online {
                    return Err("Offline and no cached Koel playback details found".into());
                }
                Err(err.into())
            }
        }
    }

    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        let inner = self.inner.lock().unwrap();
        let url = req
            .payload
            .and_then(|payload| {
                from_proto_struct::<Value>(payload)
                    .ok()?
                    .get("url")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
            })
            .unwrap_or(req.request_id);
        if url.is_empty() {
            return Err("No url or request_id provided".into());
        }
        Ok(CustomRequestResponse {
            mime_type: None,
            data: None,
            redirect_url: Some(inner.handle_custom_request(url)?),
        })
    }
}

impl_default_traits!(
    KoelExtension: PlayerEvents,
    PlayerProvider,
    DatabaseEvents,
    PreferenceEvents,
    ContextMenu,
);

impl Accounts for KoelExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        let mut inner = self.inner.lock().unwrap();
        let resp = inner.perform_account_login(args.login_status);
        info!("Got resp {resp:?}");
        Ok(PerformAccountLoginResponse {
            url: resp?,
            device_code: None,
            extra_content: None,
            ..Default::default()
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing KoelExtension");
    let extension = KoelExtension::new();
    let _ = extension.inner.lock().unwrap().sync_account();
    register_extension(Box::new(extension)).unwrap();

    let _ = api::register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            text_input_pref(
                "koel_instance_url",
                "Instance URL",
                "Full URL to your koel instance",
                None,
            ),
            text_input_pref(
                "koel_username",
                "Email",
                "Email for your koel account",
                None,
            ),
            text_input_pref(
                "koel_password",
                "Password",
                "Password for your koel account",
                None,
            ),
        ],
    });
    info!("Initialized KoelExtension");
}

fn main() {}
