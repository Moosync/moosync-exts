use std::time::Duration;

use moosync_edk::{
    MoosyncResult,
    api::{Provider, duration_to_proto, get_cache, set_cache, set_cache_with_ttl, system_time},
    types::{
        CustomRequest, CustomRequestResponse, GetRemoteUrlRequest, GetRemoteUrlResponse, Lyrics,
        PlaybackDetailsRequestedRequest, PlaybackDetailsRequestedResponse, Playlist,
        RequestedAlbumSongsRequest, RequestedAlbumSongsResponse, RequestedArtistSongsRequest,
        RequestedArtistSongsResponse, RequestedCoverArtRequest, RequestedCoverArtResponse,
        RequestedLyricsRequest, RequestedLyricsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedRecommendationsRequest, RequestedRecommendationsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse, RequestedSongFromIdRequest,
        RequestedSongFromIdResponse, ScrobbleRequest, Song, SystemTimeRequest,
        requested_cover_art_request::Item,
    },
    warn,
};
use opensubsonic::AlbumListType;

use crate::SubsonicExtension;
use crate::cache_keys;
use crate::client::SubsonicSession;
use crate::mapper::{COVER_SIZE_HIGH, is_exact_song_match, is_subsonic_song, song_raw_id};
use crate::matching::{
    EXT_COVER_URL_PREFIX, PACKAGE_NAME, VIRTUAL_ALL_SONGS, VIRTUAL_FREQUENT, VIRTUAL_HIGHEST,
    VIRTUAL_NEWEST, VIRTUAL_RANDOM, VIRTUAL_RECENT, VIRTUAL_STARRED, is_subsonic_identifier,
    next_offset_token, normalize_text, parse_offset_token, strip_package_prefix,
};
use crate::recommendations::{
    MAX_RECOMMENDATIONS, RecommendationCollector, build_analytics_seeds, history_fingerprint,
    load_top_genre_names, sample_diverse_seeds,
};

const SEARCH_CACHE_TTL_SECS: u64 = 3600;
const PLAYLIST_CACHE_TTL_SECS: u64 = 1800;
const ALBUM_CACHE_TTL_SECS: u64 = 86400;
const ARTIST_CACHE_TTL_SECS: u64 = 43200;
const SONG_CACHE_TTL_SECS: u64 = 86400;
const RECS_CACHE_TTL_SECS: u64 = 3600;

const VIRTUAL_ALBUM_PAGE_SIZE: usize = 10;
const ARTIST_ALBUM_PAGE_SIZE: usize = 5;
const MAX_RECOMMENDATION_SEEDS: usize = 5;

fn virtual_playlists() -> Vec<Playlist> {
    let entries = [
        (VIRTUAL_ALL_SONGS, "All Songs", "Browse songs across your Subsonic library"),
        (VIRTUAL_STARRED, "Starred", "Your starred tracks on Subsonic"),
        (VIRTUAL_NEWEST, "Recently Added", "Tracks from recently added albums"),
        (VIRTUAL_FREQUENT, "Most Played", "Tracks from your most played albums"),
        (VIRTUAL_RECENT, "Recently Played", "Tracks from recently played albums"),
        (VIRTUAL_HIGHEST, "Highest Rated", "Tracks from highest rated albums"),
        (VIRTUAL_RANDOM, "Random Mix", "Random tracks from your Subsonic library"),
    ];
    entries
        .into_iter()
        .map(|(id, name, desc)| Playlist {
            playlist_id: Some(id.to_owned()),
            playlist_name: name.to_owned(),
            playlist_desc: Some(desc.to_owned()),
            extension: Some(PACKAGE_NAME.to_owned()),
            library_item: Some(true),
            ..Default::default()
        })
        .collect()
}

fn find_exact_song_id(session: &SubsonicSession, song: &Song) -> Option<String> {
    let inner = song.song.as_ref()?;
    let title = inner.title.as_deref()?.trim();
    if title.is_empty() {
        return None;
    }
    let artist = song
        .artists
        .first()
        .and_then(|a| a.artist_name.as_deref())
        .unwrap_or_default()
        .trim();
    let query = if artist.is_empty() {
        title.to_owned()
    } else {
        format!("{title} {artist}")
    };
    let (_, _, candidates) = session.search_raw(&query, 0, 0, 15).ok()?;
    candidates
        .into_iter()
        .find(|candidate| is_exact_song_match(song, candidate))
        .map(|candidate| candidate.id)
}

fn build_cover_url_pair(session: &SubsonicSession, cover_id: &str) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(high) = session.cover_art_url(cover_id, Some(COVER_SIZE_HIGH)) {
        urls.push(high);
    }
    if let Some(orig) = session.cover_art_url(cover_id, None)
        && !urls.contains(&orig)
    {
        urls.push(orig);
    }
    urls
}

fn virtual_album_list_type(playlist_id: &str) -> Option<AlbumListType> {
    match playlist_id {
        VIRTUAL_ALL_SONGS => Some(AlbumListType::AlphabeticalByName),
        VIRTUAL_NEWEST => Some(AlbumListType::Newest),
        VIRTUAL_FREQUENT => Some(AlbumListType::Frequent),
        VIRTUAL_RECENT => Some(AlbumListType::Recent),
        VIRTUAL_HIGHEST => Some(AlbumListType::Highest),
        _ => None,
    }
}

impl Provider for SubsonicExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let ns = session.cache_namespace();
        let cache_key = cache_keys::search(&ns, query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let bundle = session
            .search_mapped(query, 20, 20, 50)
            .map_err(moosync_edk::MoosyncError::String)?;

        let norm_query = normalize_text(query);
        let playlists = match session.fetch_playlists() {
            Ok(all) => all
                .into_iter()
                .filter(|pl| normalize_text(&pl.playlist_name).contains(&norm_query))
                .collect(),
            Err(err) => {
                warn!("Failed to filter playlists during search: {err}");
                Vec::new()
            }
        };

        let resp = RequestedSearchResultResponse {
            songs: bundle.songs,
            albums: bundle.albums,
            artists: bundle.artists,
            playlists,
        };
        if !resp.songs.is_empty()
            || !resp.albums.is_empty()
            || !resp.artists.is_empty()
            || !resp.playlists.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(SEARCH_CACHE_TTL_SECS));
        }
        Ok(resp)
    }

    fn requested_playlists(
        &self,
        req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let ns = session.cache_namespace();
        let cache_key = cache_keys::playlists(&ns);
        let mut playlists = if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key)
        {
            cached.playlists
        } else {
            let fetched = session
                .fetch_playlists()
                .map_err(moosync_edk::MoosyncError::String)?;
            let to_cache = RequestedPlaylistsResponse {
                playlists: fetched.clone(),
            };
            let _ = set_cache_with_ttl(&cache_key, &to_cache, Some(PLAYLIST_CACHE_TTL_SECS));
            fetched
        };

        if session.show_virtual_playlists() {
            let mut combined = virtual_playlists();
            combined.append(&mut playlists);
            playlists = combined;
        }

        Ok(RequestedPlaylistsResponse { playlists })
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let raw_id = strip_package_prefix(&req.id);
        let mut session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        if raw_id == VIRTUAL_RANDOM {
            let songs = session
                .fetch_random_songs(50, None)
                .map_err(moosync_edk::MoosyncError::String)?;
            return Ok(RequestedPlaylistSongsResponse {
                songs,
                next_page_token: None,
            });
        }

        let ns = session.cache_namespace();
        let cache_key = cache_keys::playlist_songs(&ns, raw_id, req.page_token.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
            return Ok(cached);
        }

        let resp = if raw_id == VIRTUAL_STARRED {
            let songs = session
                .fetch_starred_songs()
                .map_err(moosync_edk::MoosyncError::String)?;
            RequestedPlaylistSongsResponse {
                songs,
                next_page_token: None,
            }
        } else if let Some(list_type) = virtual_album_list_type(raw_id) {
            let offset = parse_offset_token(req.page_token.as_deref());
            let (songs, album_count) = session
                .fetch_album_list_songs(list_type, VIRTUAL_ALBUM_PAGE_SIZE, offset)
                .map_err(moosync_edk::MoosyncError::String)?;
            let next_page_token = next_offset_token(offset, album_count, VIRTUAL_ALBUM_PAGE_SIZE);
            RequestedPlaylistSongsResponse {
                songs,
                next_page_token,
            }
        } else {
            let songs = session
                .fetch_playlist_songs(raw_id)
                .map_err(moosync_edk::MoosyncError::String)?;
            RequestedPlaylistSongsResponse {
                songs,
                next_page_token: None,
            }
        };

        let _ = set_cache_with_ttl(&cache_key, &resp, Some(PLAYLIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.ok_or("No artist provided")?;
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let artist_key = artist
            .artist_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .or(artist.artist_name.as_deref())
            .ok_or("Artist has no ID or name")?;
        let ns = session.cache_namespace();
        let cache_key = cache_keys::artist_songs(&ns, artist_key, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let offset = parse_offset_token(req.page_token.as_deref());
        let direct_id = artist
            .artist_id
            .as_deref()
            .filter(|id| is_subsonic_identifier(id) || artist.extension.as_deref() == Some(PACKAGE_NAME))
            .map(strip_package_prefix);

        let resolved_id = if let Some(id) = direct_id {
            Some(id.to_owned())
        } else if let Some(name) = artist.artist_name.as_deref().filter(|n| !n.trim().is_empty()) {
            let norm_name = normalize_text(name);
            let (raw_artists, _, _) = session
                .search_raw(name, 10, 0, 0)
                .map_err(moosync_edk::MoosyncError::String)?;
            raw_artists
                .into_iter()
                .find(|candidate| normalize_text(&candidate.name) == norm_name)
                .map(|candidate| candidate.id)
        } else {
            None
        };

        let resp = if let Some(artist_id) = resolved_id {
            let (songs, fetched_albums) = session
                .fetch_artist_songs_page(&artist_id, offset, ARTIST_ALBUM_PAGE_SIZE)
                .map_err(moosync_edk::MoosyncError::String)?;
            let next_page_token =
                next_offset_token(offset, fetched_albums, ARTIST_ALBUM_PAGE_SIZE);
            RequestedArtistSongsResponse {
                songs,
                next_page_token,
            }
        } else if let Some(name) = artist.artist_name.as_deref().filter(|n| !n.trim().is_empty())
            && offset == 0
        {
            let songs = session
                .fetch_top_songs(name, 50)
                .map_err(moosync_edk::MoosyncError::String)?;
            RequestedArtistSongsResponse {
                songs,
                next_page_token: None,
            }
        } else {
            RequestedArtistSongsResponse::default()
        };

        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ARTIST_CACHE_TTL_SECS));
        }
        Ok(resp)
    }

    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.ok_or("No album provided")?;
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let album_key = album
            .album_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .or(album.album_name.as_deref())
            .ok_or("Album has no ID or name")?;
        let ns = session.cache_namespace();
        let cache_key = cache_keys::album_songs(&ns, album_key);
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let direct_id = album
            .album_id
            .as_deref()
            .filter(|id| is_subsonic_identifier(id) || album.extension.as_deref() == Some(PACKAGE_NAME))
            .map(strip_package_prefix);

        let resolved_id = if let Some(id) = direct_id {
            Some(id.to_owned())
        } else if let Some(name) = album.album_name.as_deref().filter(|n| !n.trim().is_empty()) {
            let norm_name = normalize_text(name);
            let norm_artist = album.album_artist.as_deref().map(normalize_text);
            let (_, raw_albums, _) = session
                .search_raw(name, 0, 15, 0)
                .map_err(moosync_edk::MoosyncError::String)?;
            raw_albums
                .into_iter()
                .find(|candidate| {
                    if normalize_text(&candidate.name) != norm_name {
                        return false;
                    }
                    match norm_artist.as_deref().filter(|a| !a.is_empty()) {
                        Some(expected) => candidate
                            .artist
                            .as_deref()
                            .is_some_and(|actual| normalize_text(actual) == expected),
                        None => true,
                    }
                })
                .map(|candidate| candidate.id)
        } else {
            None
        };

        let songs = if let Some(album_id) = resolved_id {
            session
                .fetch_album_songs(&album_id)
                .map_err(moosync_edk::MoosyncError::String)?
        } else {
            Vec::new()
        };

        let resp = RequestedAlbumSongsResponse {
            songs,
            next_page_token: None,
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ALBUM_CACHE_TTL_SECS));
        }
        Ok(resp)
    }

    fn requested_song_from_id(
        &self,
        req: RequestedSongFromIdRequest,
    ) -> MoosyncResult<RequestedSongFromIdResponse> {
        let raw_id = strip_package_prefix(&req.id);
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let ns = session.cache_namespace();
        let cache_key = cache_keys::song(&ns, raw_id);
        if let Ok(Some(cached)) = get_cache::<Song>(&cache_key) {
            return Ok(RequestedSongFromIdResponse { song: Some(cached) });
        }

        let song = session
            .fetch_song_mapped(raw_id)
            .map_err(moosync_edk::MoosyncError::String)?;
        let _ = set_cache_with_ttl(&cache_key, &song, Some(SONG_CACHE_TTL_SECS));
        Ok(RequestedSongFromIdResponse { song: Some(song) })
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("No song provided")?;
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        if is_subsonic_song(&song) {
            let raw_id = song_raw_id(&song).ok_or("Subsonic song is missing ID")?;
            let url = session
                .stream_url(&raw_id)
                .map_err(moosync_edk::MoosyncError::String)?;
            let cache_key = session.stream_cache_key(&raw_id);
            let duration = song.song.and_then(|inner| inner.duration);
            return Ok(PlaybackDetailsRequestedResponse {
                url,
                duration,
                cache_key: Some(cache_key),
                ..Default::default()
            });
        }

        // Cross-provider fallback: only resolve if the exact song exists on Subsonic.
        let inner = song.song.as_ref().ok_or("No inner song provided")?;
        let title = inner.title.as_deref().unwrap_or_default().trim();
        if title.is_empty() {
            return Err("No exact Subsonic match found".into());
        }
        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or_default()
            .trim();
        let query = if artist.is_empty() {
            title.to_owned()
        } else {
            format!("{title} {artist}")
        };

        let (_, _, candidates) = session
            .search_raw(&query, 0, 0, 15)
            .map_err(moosync_edk::MoosyncError::String)?;
        let Some(matched) = candidates
            .into_iter()
            .find(|candidate| is_exact_song_match(&song, candidate))
        else {
            return Err("No exact Subsonic match found".into());
        };

        let url = session
            .stream_url(&matched.id)
            .map_err(moosync_edk::MoosyncError::String)?;
        let cache_key = session.stream_cache_key(&matched.id);
        let duration = matched
            .duration
            .filter(|secs| *secs >= 0)
            .map(|secs| duration_to_proto(Duration::from_secs(secs as u64)))
            .or_else(|| inner.duration.clone());

        Ok(PlaybackDetailsRequestedResponse {
            url,
            duration,
            cache_key: Some(cache_key),
            ..Default::default()
        })
    }

    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let target = req
            .payload
            .and_then(|payload| {
                crate::config::google_struct_to_serde(payload)
                    .get("url")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or(req.request_id);
        if target.is_empty() {
            return Err("No url or request_id provided".into());
        }

        if let Some(cover_id) = target.strip_prefix(EXT_COVER_URL_PREFIX) {
            let redirect_url = session
                .cover_art_url(cover_id, Some(COVER_SIZE_HIGH))
                .ok_or("Failed to build Subsonic cover URL")?;
            return Ok(CustomRequestResponse {
                mime_type: None,
                data: None,
                redirect_url: Some(redirect_url),
            });
        }

        let song_id = strip_package_prefix(&target);
        let redirect_url = session
            .stream_url(song_id)
            .map_err(moosync_edk::MoosyncError::String)?;
        Ok(CustomRequestResponse {
            mime_type: None,
            data: None,
            redirect_url: Some(redirect_url),
        })
    }

    fn get_remote_url(&self, req: GetRemoteUrlRequest) -> MoosyncResult<GetRemoteUrlResponse> {
        let song = req.song.ok_or("No song provided")?;
        if !is_subsonic_song(&song) {
            return Err("Not a Subsonic song".into());
        }
        let raw_id = song_raw_id(&song).ok_or("Subsonic song is missing ID")?;
        let session = self.session.lock().unwrap();
        let url = session
            .stream_url(&raw_id)
            .map_err(moosync_edk::MoosyncError::String)?;
        Ok(GetRemoteUrlResponse { url })
    }

    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let has_related = !req.related_songs.is_empty();
        let fingerprint = has_related.then(|| history_fingerprint(&req.related_songs));

        let mut session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let ns = session.cache_namespace();
        let cache_key = cache_keys::recommendations(&ns, fingerprint.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key)
        {
            return Ok(cached);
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
        let mut collector = RecommendationCollector::from_seeds(seed_source, MAX_RECOMMENDATIONS);

        for seed in sample_diverse_seeds(seed_source, MAX_RECOMMENDATION_SEEDS) {
            if collector.is_full() {
                break;
            }
            let seed_id = if is_subsonic_song(seed) {
                song_raw_id(seed)
            } else {
                find_exact_song_id(&session, seed)
            };
            if let Some(id) = seed_id
                && let Ok(similar) = session.fetch_similar_songs(&id, 15)
            {
                for song in similar {
                    collector.push_unique(song);
                }
            }
        }

        if !collector.is_full() {
            for genre in load_top_genre_names(3) {
                if collector.is_full() {
                    break;
                }
                if let Ok(songs) = session.fetch_random_songs(15, Some(&genre)) {
                    for song in songs {
                        collector.push_unique(song);
                    }
                }
            }
        }

        if !collector.is_full()
            && let Ok(random_songs) = session.fetch_random_songs(MAX_RECOMMENDATIONS, None)
        {
            for song in random_songs {
                collector.push_unique(song);
            }
        }

        if !collector.is_full()
            && let Ok(starred) = session.fetch_starred_songs()
        {
            for song in starred {
                collector.push_unique(song);
            }
        }

        let resp = RequestedRecommendationsResponse {
            songs: collector.into_songs(),
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(RECS_CACHE_TTL_SECS));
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

        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Ok(RequestedCoverArtResponse {
                cover_urls: Vec::new(),
            });
        }
        let ns = session.cache_namespace();

        let (kind, key) = match &item {
            Item::Song(song) => {
                let id_or_track = if is_subsonic_song(song) {
                    song_raw_id(song).unwrap_or_default()
                } else {
                    let title = song
                        .song
                        .as_ref()
                        .and_then(|s| s.title.as_deref())
                        .unwrap_or_default();
                    let artist = song
                        .artists
                        .first()
                        .and_then(|a| a.artist_name.as_deref())
                        .unwrap_or_default();
                    format!("{title}:{artist}")
                };
                ("song", id_or_track)
            }
            Item::Album(album) => {
                let id_or_name = album
                    .album_id
                    .as_deref()
                    .filter(|id| is_subsonic_identifier(id) || album.extension.as_deref() == Some(PACKAGE_NAME))
                    .map(|id| strip_package_prefix(id).to_owned())
                    .unwrap_or_else(|| {
                        let name = album.album_name.as_deref().unwrap_or_default();
                        let artist = album.album_artist.as_deref().unwrap_or_default();
                        format!("{name}:{artist}")
                    });
                ("album", id_or_name)
            }
            Item::Artist(artist) => {
                let id_or_name = artist
                    .artist_id
                    .as_deref()
                    .filter(|id| is_subsonic_identifier(id) || artist.extension.as_deref() == Some(PACKAGE_NAME))
                    .map(|id| strip_package_prefix(id).to_owned())
                    .unwrap_or_else(|| artist.artist_name.clone().unwrap_or_default());
                ("artist", id_or_name)
            }
        };

        let cache_key = cache_keys::cover_art(&ns, kind, &key);
        if let Ok(Some(cached)) = get_cache::<RequestedCoverArtResponse>(&cache_key) {
            return Ok(cached);
        }
        if !self.attempted_cover_keys.lock().unwrap().insert(cache_key.clone()) {
            return Ok(RequestedCoverArtResponse {
                cover_urls: Vec::new(),
            });
        }

        let cover_urls = match item {
            Item::Song(song) => {
                let cover_id = if is_subsonic_song(&song) {
                    song_raw_id(&song)
                        .and_then(|id| session.fetch_song_raw(&id).ok())
                        .and_then(|child| child.cover_art)
                } else {
                    find_exact_song_id(&session, &song)
                        .and_then(|id| session.fetch_song_raw(&id).ok())
                        .and_then(|child| child.cover_art)
                };
                cover_id
                    .as_deref()
                    .map(|cid| build_cover_url_pair(&session, cid))
                    .unwrap_or_default()
            }
            Item::Album(album) => {
                let direct_id = album
                    .album_id
                    .as_deref()
                    .filter(|id| is_subsonic_identifier(id) || album.extension.as_deref() == Some(PACKAGE_NAME))
                    .map(strip_package_prefix);
                let cover_id = if let Some(id) = direct_id {
                    session
                        .fetch_album_children(id)
                        .ok()
                        .and_then(|children| children.into_iter().find_map(|c| c.cover_art))
                } else if let Some(name) = album.album_name.as_deref().filter(|n| !n.trim().is_empty()) {
                    let norm_name = normalize_text(name);
                    let norm_artist = album.album_artist.as_deref().map(normalize_text);
                    session
                        .search_raw(name, 0, 10, 0)
                        .ok()
                        .and_then(|(_, albums, _)| {
                            albums.into_iter().find_map(|candidate| {
                                if normalize_text(&candidate.name) != norm_name {
                                    return None;
                                }
                                if let Some(expected) = norm_artist.as_deref().filter(|a| !a.is_empty())
                                    && !candidate
                                        .artist
                                        .as_deref()
                                        .is_some_and(|actual| normalize_text(actual) == expected)
                                {
                                    return None;
                                }
                                candidate.cover_art
                            })
                        })
                } else {
                    None
                };
                cover_id
                    .as_deref()
                    .map(|cid| build_cover_url_pair(&session, cid))
                    .unwrap_or_default()
            }
            Item::Artist(artist) => {
                let direct_id = artist
                    .artist_id
                    .as_deref()
                    .filter(|id| is_subsonic_identifier(id) || artist.extension.as_deref() == Some(PACKAGE_NAME))
                    .map(|id| strip_package_prefix(id).to_owned());
                let resolved_id = direct_id.or_else(|| {
                    let name = artist.artist_name.as_deref()?.trim();
                    if name.is_empty() {
                        return None;
                    }
                    let norm_name = normalize_text(name);
                    let (artists, _, _) = session.search_raw(name, 10, 0, 0).ok()?;
                    artists
                        .into_iter()
                        .find(|candidate| normalize_text(&candidate.name) == norm_name)
                        .map(|candidate| candidate.id)
                });
                resolved_id
                    .as_deref()
                    .map(|id| session.fetch_cover_urls_for_artist(id))
                    .unwrap_or_default()
            }
        };

        let resp = RequestedCoverArtResponse { cover_urls };
        if !resp.cover_urls.is_empty() {
            let _ = set_cache(&cache_key, &resp);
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

        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Ok(RequestedLyricsResponse { lyrics: None });
        }

        let ns = session.cache_namespace();
        let title = song.song.as_ref().and_then(|s| s.title.as_deref());
        let artist = song.artists.first().and_then(|a| a.artist_name.as_deref());

        let key = if is_subsonic_song(&song) {
            song_raw_id(&song).unwrap_or_default()
        } else {
            format!("{}:{}", title.unwrap_or_default(), artist.unwrap_or_default())
        };
        let cache_key = cache_keys::lyrics(&ns, &key);
        if let Ok(Some(cached)) = get_cache::<Lyrics>(&cache_key) {
            return Ok(RequestedLyricsResponse {
                lyrics: Some(cached),
            });
        }
        if !self.attempted_lyrics_keys.lock().unwrap().insert(cache_key.clone()) {
            return Ok(RequestedLyricsResponse { lyrics: None });
        }

        let subsonic_song_id = if is_subsonic_song(&song) {
            song_raw_id(&song)
        } else {
            find_exact_song_id(&session, &song)
        };

        let lyrics = session.fetch_lyrics(subsonic_song_id.as_deref(), artist, title);
        if let Some(ref found) = lyrics {
            let _ = set_cache(&cache_key, found);
        }
        Ok(RequestedLyricsResponse { lyrics })
    }

    fn scrobble(&self, req: ScrobbleRequest) -> MoosyncResult<()> {
        let Some(song) = req.song else {
            return Ok(());
        };
        if !is_subsonic_song(&song) {
            return Ok(());
        }
        let Some(raw_id) = song_raw_id(&song) else {
            return Ok(());
        };

        let session = self.session.lock().unwrap();
        if !session.is_connected() || !session.scrobble_enabled() {
            return Ok(());
        }

        let now_ms = system_time(SystemTimeRequest {})
            .ok()
            .map(|resp| (resp.timestamp as i64) * 1000);
        if let Err(err) = session.scrobble(&raw_id, now_ms, true) {
            warn!("Subsonic scrobble failed for {raw_id}: {err}");
        }
        Ok(())
    }
}
