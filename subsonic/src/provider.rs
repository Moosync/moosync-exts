//! `Provider` trait implementation exposing Subsonic search, library, playback, lyrics, and art.

use std::time::Duration;

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{
        Provider, duration_to_proto, from_proto_struct, get_cache, is_online, set_cache,
        set_cache_with_ttl, unix_timestamp,
    },
    error,
    types::{Album, Artist, CustomRequest, CustomRequestResponse, GetRemoteUrlRequest,
        GetRemoteUrlResponse, Lyrics, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, Playlist, RequestedAlbumSongsRequest,
        RequestedAlbumSongsResponse, RequestedArtistSongsRequest, RequestedArtistSongsResponse,
        RequestedCoverArtRequest, RequestedCoverArtResponse, RequestedLyricsRequest,
        RequestedLyricsResponse, RequestedPlaylistSongsRequest, RequestedPlaylistSongsResponse,
        RequestedPlaylistsRequest, RequestedPlaylistsResponse, RequestedRecommendationsRequest,
        RequestedRecommendationsResponse, RequestedSearchResultRequest,
        RequestedSearchResultResponse, RequestedSongFromIdRequest, RequestedSongFromIdResponse,
        ScrobbleRequest, Song, requested_cover_art_request::Item,
    },
    warn,
};
use opensubsonic::{
    AlbumListType,
    data::{AlbumId3, Child},
};

use crate::SubsonicExtension;
use crate::cache_keys::{
    self, ALBUM_CACHE_TTL_SECS, ARTIST_CACHE_TTL_SECS, PLAYLIST_CACHE_TTL_SECS,
    RECS_EXPLORE_CACHE_TTL_SECS, RECS_HISTORY_CACHE_TTL_SECS, SEARCH_CACHE_TTL_SECS,
    SONG_CACHE_TTL_SECS,
};
use crate::client::SubsonicSession;
use moosync_edk::serde_json::Value as JsonValue;
use crate::mapper::{COVER_SIZE_HIGH, is_exact_song_match, is_subsonic_song, song_raw_id};
use crate::matching::{
    EXT_COVER_URL_PREFIX, PACKAGE_NAME, VIRTUAL_ALL_SONGS, VIRTUAL_FREQUENT, VIRTUAL_HIGHEST,
    VIRTUAL_NEWEST, VIRTUAL_RANDOM, VIRTUAL_RECENT, VIRTUAL_STARRED, extract_subsonic_entity_id,
    next_offset_token, next_slice_token, normalize_text, paginate_slice, parse_offset_token,
    strip_package_prefix,
};
use crate::recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds, history_fingerprint,
    load_top_genre_names, resolve_recommendation_limit, sample_diverse_seeds,
};

pub(crate) const SONG_PAGE_SIZE: usize = 100;
const VIRTUAL_ALBUM_PAGE_SIZE: usize = 10;
const ARTIST_ALBUM_PAGE_SIZE: usize = 5;
const RANDOM_PAGE_SIZE: usize = 50;
const RANDOM_MAX_PAGES: usize = 4;
const MAX_RECOMMENDATION_SEEDS: usize = 5;

/// Builds the list of virtual smart playlists backed by Subsonic list endpoints.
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

/// Maps a virtual playlist ID to its backing Subsonic `AlbumListType`.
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

/// Searches Subsonic for the first track that exactly matches `song`.
fn find_exact_song(session: &SubsonicSession, song: &Song) -> Option<Child> {
    let title = song.song.as_ref()?.title.as_deref()?.trim();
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
}

/// Searches Subsonic for an album matching `album`'s normalized name and optional artist.
fn find_album_match(session: &SubsonicSession, album: &Album) -> Option<AlbumId3> {
    let name = album.album_name.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    let norm_name = normalize_text(name);
    let norm_artist = album.album_artist.as_deref().map(normalize_text);
    let (_, albums, _) = session.search_raw(name, 0, 15, 0).ok()?;
    albums.into_iter().find(|candidate| {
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
}

/// Searches Subsonic for an artist ID matching `name` case-insensitively.
fn find_artist_id_by_name(session: &SubsonicSession, name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let norm_name = normalize_text(trimmed);
    let (artists, _, _) = session.search_raw(trimmed, 10, 0, 0).ok()?;
    artists
        .into_iter()
        .find(|candidate| normalize_text(&candidate.name) == norm_name)
        .map(|candidate| candidate.id)
}

/// Resolves a raw Subsonic artist ID from direct metadata or an exact name search.
fn resolve_subsonic_artist_id(session: &SubsonicSession, artist: &Artist) -> Option<String> {
    if let Some(id) = extract_subsonic_entity_id(artist.artist_id.as_deref(), artist.extension.as_deref()) {
        return Some(id.to_owned());
    }
    find_artist_id_by_name(session, artist.artist_name.as_deref()?)
}

/// Resolves a raw Subsonic album ID from direct metadata or an exact name/artist search.
fn resolve_subsonic_album_id(session: &SubsonicSession, album: &Album) -> Option<String> {
    if let Some(id) = extract_subsonic_entity_id(album.album_id.as_deref(), album.extension.as_deref()) {
        return Some(id.to_owned());
    }
    find_album_match(session, album).map(|matched| matched.id)
}

/// Returns high-resolution and original Subsonic cover art URLs for `cover_id`.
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

/// Computes the cover art cache key tuple `(kind, key)` for a cover art request item.
fn cover_cache_key(item: &Item) -> (&'static str, String) {
    match item {
        Item::Song(song) => {
            let key = if is_subsonic_song(song) {
                song_raw_id(song).unwrap_or_default()
            } else {
                let title = song.song.as_ref().and_then(|s| s.title.as_deref()).unwrap_or_default();
                let artist = song.artists.first().and_then(|a| a.artist_name.as_deref()).unwrap_or_default();
                format!("{title}:{artist}")
            };
            ("song", key)
        }
        Item::Album(album) => {
            let key = extract_subsonic_entity_id(album.album_id.as_deref(), album.extension.as_deref())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    let name = album.album_name.as_deref().unwrap_or_default();
                    let artist = album.album_artist.as_deref().unwrap_or_default();
                    format!("{name}:{artist}")
                });
            ("album", key)
        }
        Item::Artist(artist) => {
            let key = extract_subsonic_entity_id(artist.artist_id.as_deref(), artist.extension.as_deref())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| artist.artist_name.clone().unwrap_or_default());
            ("artist", key)
        }
    }
}

/// Resolves cover art URLs for a Subsonic or cross-provider `song`.
fn resolve_song_cover(session: &SubsonicSession, song: &Song) -> Vec<String> {
    let cover_id = if is_subsonic_song(song) {
        song_raw_id(song)
            .and_then(|id| session.fetch_song_raw(&id).ok())
            .and_then(|child| child.cover_art)
    } else {
        find_exact_song(session, song).and_then(|child| child.cover_art)
    };
    cover_id
        .as_deref()
        .map(|cid| build_cover_url_pair(session, cid))
        .unwrap_or_default()
}

/// Resolves cover art URLs for a Subsonic or cross-provider `album`.
fn resolve_album_cover(session: &SubsonicSession, album: &Album) -> Vec<String> {
    let cover_id = match extract_subsonic_entity_id(album.album_id.as_deref(), album.extension.as_deref()) {
        Some(id) => session
            .fetch_album_children(id)
            .ok()
            .and_then(|children| children.into_iter().find_map(|c| c.cover_art)),
        None => find_album_match(session, album).and_then(|matched| matched.cover_art),
    };
    cover_id
        .as_deref()
        .map(|cid| build_cover_url_pair(session, cid))
        .unwrap_or_default()
}

/// Resolves cover art URLs for a Subsonic or cross-provider `artist`.
fn resolve_artist_cover(session: &SubsonicSession, artist: &Artist) -> Vec<String> {
    resolve_subsonic_artist_id(session, artist)
        .map(|id| session.fetch_cover_urls_for_artist(&id))
        .unwrap_or_default()
}

/// Populates `collector` with similar Subsonic tracks for up to `MAX_RECOMMENDATION_SEEDS` seeds.
fn populate_similar_seed_songs(
    session: &SubsonicSession,
    seed_source: &[Song],
    per_seed_count: usize,
    collector: &mut RecommendationCollector,
) {
    for seed in sample_diverse_seeds(seed_source, MAX_RECOMMENDATION_SEEDS) {
        if collector.is_full() {
            break;
        }
        let seed_id = if is_subsonic_song(seed) {
            song_raw_id(seed)
        } else {
            find_exact_song(session, seed).map(|child| child.id)
        };
        if let Some(id) = seed_id {
            match session.fetch_similar_songs(&id, i32::try_from(per_seed_count).unwrap_or(15)) {
                Ok(similar) => collector.extend_unique(similar),
                Err(err) => warn!("Subsonic getSimilarSongs failed for {id}: {err}"),
            }
        }
    }
}

/// Backfills `collector` with top-genre random songs, general random songs, and starred tracks.
fn populate_fallback_songs(
    session: &mut SubsonicSession,
    per_seed_count: usize,
    limit: usize,
    collector: &mut RecommendationCollector,
) {
    if !collector.is_full() {
        for genre in load_top_genre_names(3) {
            if collector.is_full() {
                break;
            }
            match session.fetch_random_songs(per_seed_count, Some(&genre)) {
                Ok(songs) => collector.extend_unique(songs),
                Err(err) => warn!("Subsonic genre random songs failed for '{genre}': {err}"),
            }
        }
    }
    if !collector.is_full() {
        match session.fetch_random_songs(limit, None) {
            Ok(random_songs) => collector.extend_unique(random_songs),
            Err(err) => warn!("Subsonic random songs fallback failed: {err}"),
        }
    }
    if !collector.is_full() {
        match session.fetch_starred_songs() {
            Ok(starred) => collector.extend_unique(starred),
            Err(err) => warn!("Subsonic starred songs fallback failed: {err}"),
        }
    }
}

impl Provider for SubsonicExtension {
    /// Searches Subsonic songs, albums, artists, and filters matching user playlists.
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let session = self.session.lock().unwrap();
        let query_kind = crate::url_parser::classify_query(query, session.server_url());
        if matches!(
            query_kind,
            crate::url_parser::SubsonicQuery::ForeignUrl
                | crate::url_parser::SubsonicQuery::UnsupportedServerUrl
        ) {
            return Ok(RequestedSearchResultResponse::default());
        }

        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let cache_key = cache_keys::search(&session.cache_namespace(), query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        if !matches!(query_kind, crate::url_parser::SubsonicQuery::SearchTerm) {
            let mut resp = RequestedSearchResultResponse::default();
            match query_kind {
                crate::url_parser::SubsonicQuery::Song(id) => {
                    if let Ok(song) = session.fetch_song_mapped(&id) {
                        resp.songs.push(song);
                    }
                }
                crate::url_parser::SubsonicQuery::Album(id) => {
                    if let Ok(album) = session.fetch_album_mapped(&id) {
                        resp.albums.push(album);
                    }
                }
                crate::url_parser::SubsonicQuery::Artist(id) => {
                    if let Ok(artist) = session.fetch_artist_mapped(&id) {
                        resp.artists.push(artist);
                    }
                }
                crate::url_parser::SubsonicQuery::Playlist(id) => {
                    if let Ok(playlist) = session.fetch_playlist_mapped(&id) {
                        resp.playlists.push(playlist);
                    }
                }
                crate::url_parser::SubsonicQuery::GenericItem(id) => {
                    if let Ok(album) = session.fetch_album_mapped(&id) {
                        resp.albums.push(album);
                    } else if let Ok(artist) = session.fetch_artist_mapped(&id) {
                        resp.artists.push(artist);
                    } else if let Ok(song) = session.fetch_song_mapped(&id) {
                        resp.songs.push(song);
                    } else if let Ok(playlist) = session.fetch_playlist_mapped(&id) {
                        resp.playlists.push(playlist);
                    }
                }
                _ => {}
            }
            if !resp.songs.is_empty()
                || !resp.albums.is_empty()
                || !resp.artists.is_empty()
                || !resp.playlists.is_empty()
            {
                let _ = set_cache_with_ttl(&cache_key, &resp, Some(SEARCH_CACHE_TTL_SECS));
            }
            return Ok(resp);
        }

        let bundle = session
            .search_mapped(query, 20, 20, 50)
            .map_err(MoosyncError::String)?;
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

    /// Returns user playlists, optionally prepending virtual smart playlists.
    fn requested_playlists(
        &self,
        req: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let cache_key = cache_keys::playlists(&session.cache_namespace());
        let mut playlists = if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key)
        {
            cached.playlists
        } else {
            let fetched = session.fetch_playlists().map_err(MoosyncError::String)?;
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

    /// Returns tracks for real Subsonic playlists or paginated virtual smart playlists.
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
            let page = parse_offset_token(req.page_token.as_deref());
            if page >= RANDOM_MAX_PAGES {
                return Ok(RequestedPlaylistSongsResponse::default());
            }
            let songs = session
                .fetch_random_songs(RANDOM_PAGE_SIZE, None)
                .map_err(MoosyncError::String)?;
            let next_page_token = (songs.len() >= RANDOM_PAGE_SIZE && page + 1 < RANDOM_MAX_PAGES)
                .then(|| (page + 1).to_string());
            return Ok(RequestedPlaylistSongsResponse {
                songs,
                next_page_token,
            });
        }

        let cache_key =
            cache_keys::playlist_songs(&session.cache_namespace(), raw_id, req.page_token.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
            return Ok(cached);
        }

        let offset = parse_offset_token(req.page_token.as_deref());
        let resp = if raw_id == VIRTUAL_STARRED {
            let mem_key = "playlist:__virtual__:starred";
            let songs = if offset > 0 && !req.refresh {
                match session.get_cached_song_list(mem_key) {
                    Some(cached) => cached.to_vec(),
                    None => {
                        let fetched = session
                            .fetch_starred_songs()
                            .map_err(MoosyncError::String)?;
                        session.put_cached_song_list(mem_key.to_owned(), fetched.clone());
                        fetched
                    }
                }
            } else {
                let fetched = session
                    .fetch_starred_songs()
                    .map_err(MoosyncError::String)?;
                session.put_cached_song_list(mem_key.to_owned(), fetched.clone());
                fetched
            };
            let (page, next_page_token) = paginate_slice(songs, offset, SONG_PAGE_SIZE);
            RequestedPlaylistSongsResponse {
                songs: page,
                next_page_token,
            }
        } else if let Some(list_type) = virtual_album_list_type(raw_id) {
            let (songs, album_count) = session
                .fetch_album_list_songs(list_type, VIRTUAL_ALBUM_PAGE_SIZE, offset)
                .map_err(MoosyncError::String)?;
            let next_page_token = next_offset_token(offset, album_count, VIRTUAL_ALBUM_PAGE_SIZE);
            RequestedPlaylistSongsResponse {
                songs,
                next_page_token,
            }
        } else {
            let mem_key = format!("playlist:{raw_id}");
            let songs = if offset > 0 && !req.refresh {
                match session.get_cached_song_list(&mem_key) {
                    Some(cached) => cached.to_vec(),
                    None => {
                        let fetched = session
                            .fetch_playlist_songs(raw_id)
                            .map_err(MoosyncError::String)?;
                        session.put_cached_song_list(mem_key, fetched.clone());
                        fetched
                    }
                }
            } else {
                let fetched = session
                    .fetch_playlist_songs(raw_id)
                    .map_err(MoosyncError::String)?;
                session.put_cached_song_list(mem_key, fetched.clone());
                fetched
            };
            let (page, next_page_token) = paginate_slice(songs, offset, SONG_PAGE_SIZE);
            RequestedPlaylistSongsResponse {
                songs: page,
                next_page_token,
            }
        };

        let _ = set_cache_with_ttl(&cache_key, &resp, Some(PLAYLIST_CACHE_TTL_SECS));
        Ok(resp)
    }

    /// Returns paginated tracks for a Subsonic artist or falls back to `getTopSongs` by name.
    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.ok_or("No artist provided")?;
        let mut session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let artist_key = artist
            .artist_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .or(artist.artist_name.as_deref())
            .ok_or("Artist has no ID or name")?;
        let cache_key =
            cache_keys::artist_songs(&session.cache_namespace(), artist_key, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let offset = parse_offset_token(req.page_token.as_deref());
        let resp = if let Some(artist_id) = resolve_subsonic_artist_id(&session, &artist) {
            let (songs, fetched_albums, total_albums) = session
                .fetch_artist_songs_page(&artist_id, offset, ARTIST_ALBUM_PAGE_SIZE)
                .map_err(MoosyncError::String)?;
            let next_page_token = next_slice_token(offset, fetched_albums, total_albums);
            RequestedArtistSongsResponse {
                songs,
                next_page_token,
            }
        } else if let Some(name) = artist.artist_name.as_deref().filter(|n| !n.trim().is_empty()) {
            let mem_key = format!("artist_top:{}", name.trim().to_lowercase());
            let songs = if offset > 0 {
                match session.get_cached_song_list(&mem_key) {
                    Some(cached) => cached.to_vec(),
                    None => {
                        let fetched = session
                            .fetch_top_songs(name, 50)
                            .map_err(MoosyncError::String)?;
                        session.put_cached_song_list(mem_key, fetched.clone());
                        fetched
                    }
                }
            } else {
                let fetched = session
                    .fetch_top_songs(name, 50)
                    .map_err(MoosyncError::String)?;
                session.put_cached_song_list(mem_key, fetched.clone());
                fetched
            };
            let (page, next_page_token) = paginate_slice(songs, offset, SONG_PAGE_SIZE);
            RequestedArtistSongsResponse {
                songs: page,
                next_page_token,
            }
        } else {
            RequestedArtistSongsResponse::default()
        };

        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ARTIST_CACHE_TTL_SECS));
        }
        Ok(resp)
    }

    /// Returns tracks for an album resolved by Subsonic ID or exact name/artist match.
    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.ok_or("No album provided")?;
        let mut session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let album_key = album
            .album_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .or(album.album_name.as_deref())
            .ok_or("Album has no ID or name")?;
        let cache_key =
            cache_keys::album_songs(&session.cache_namespace(), album_key, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let offset = parse_offset_token(req.page_token.as_deref());
        let (songs, next_page_token) = match resolve_subsonic_album_id(&session, &album) {
            Some(album_id) => {
                let mem_key = format!("album:{album_id}");
                let all_songs = if offset > 0 {
                    match session.get_cached_song_list(&mem_key) {
                        Some(cached) => cached.to_vec(),
                        None => {
                            let fetched = session
                                .fetch_album_songs(&album_id)
                                .map_err(MoosyncError::String)?;
                            session.put_cached_song_list(mem_key, fetched.clone());
                            fetched
                        }
                    }
                } else {
                    let fetched = session
                        .fetch_album_songs(&album_id)
                        .map_err(MoosyncError::String)?;
                    session.put_cached_song_list(mem_key, fetched.clone());
                    fetched
                };
                paginate_slice(all_songs, offset, SONG_PAGE_SIZE)
            }
            None => (Vec::new(), None),
        };

        let resp = RequestedAlbumSongsResponse {
            songs,
            next_page_token,
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ALBUM_CACHE_TTL_SECS));
        }
        Ok(resp)
    }

    /// Fetches full metadata for a single Subsonic track by ID.
    fn requested_song_from_id(
        &self,
        req: RequestedSongFromIdRequest,
    ) -> MoosyncResult<RequestedSongFromIdResponse> {
        let raw_id = strip_package_prefix(&req.id);
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let cache_key = cache_keys::song(&session.cache_namespace(), raw_id);
        if let Ok(Some(cached)) = get_cache::<Song>(&cache_key) {
            return Ok(RequestedSongFromIdResponse { song: Some(cached) });
        }

        let song = session
            .fetch_song_mapped(raw_id)
            .map_err(MoosyncError::String)?;
        let _ = set_cache_with_ttl(&cache_key, &song, Some(SONG_CACHE_TTL_SECS));
        Ok(RequestedSongFromIdResponse { song: Some(song) })
    }

    /// Resolves a streaming URL and deterministic cache key for Subsonic or exact-matched tracks.
    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("No song provided")?;
        let online = is_online();
        let session = self.session.lock().unwrap();
        let namespace = session.cache_namespace();

        if is_subsonic_song(&song) {
            let raw_id = song_raw_id(&song).ok_or("Subsonic song is missing ID")?;
            let offline_key = cache_keys::playback_offline(&namespace, &raw_id);
            match session.stream_url(&raw_id) {
                Ok(url) => {
                    let cache_key = session.stream_cache_key(&raw_id);
                    let duration = song.song.and_then(|inner| inner.duration);
                    let resp = PlaybackDetailsRequestedResponse {
                        url,
                        duration,
                        cache_key: Some(cache_key),
                        ..Default::default()
                    };
                    if let Err(err) =
                        set_cache_with_ttl(&offline_key, &resp, None)
                    {
                        error!(
                            "Failed to save offline playback cache for {}: {:?}",
                            raw_id, err
                        );
                    }
                    return Ok(resp);
                }
                Err(err) => {
                    if let Ok(Some(cached)) =
                        get_cache::<PlaybackDetailsRequestedResponse>(&offline_key)
                        && !cached.url.is_empty()
                    {
                        return Ok(cached);
                    }
                    return Err(MoosyncError::String(err));
                }
            }
        }

        let title = song
            .song
            .as_ref()
            .and_then(|inner| inner.title.as_deref())
            .unwrap_or("");
        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or("");
        let fallback_key = cache_keys::fallback_playback(&namespace, title, artist);
        if !online {
            return get_cache::<PlaybackDetailsRequestedResponse>(&fallback_key)
                .ok()
                .flatten()
                .filter(|r| !r.url.is_empty())
                .ok_or_else(|| {
                    "Offline and no cached Subsonic playback details found".into()
                });
        }

        if !session.is_connected() {
            if let Ok(Some(cached)) =
                get_cache::<PlaybackDetailsRequestedResponse>(&fallback_key)
                && !cached.url.is_empty()
            {
                return Ok(cached);
            }
            return Err("Not connected to a Subsonic server".into());
        }

        let Some(matched) = find_exact_song(&session, &song) else {
            return Err("No exact Subsonic match found".into());
        };
        let url = session
            .stream_url(&matched.id)
            .map_err(MoosyncError::String)?;
        let cache_key = session.stream_cache_key(&matched.id);
        let duration = matched
            .duration
            .filter(|secs| *secs >= 0)
            .map(|secs| duration_to_proto(Duration::from_secs(secs as u64)))
            .or_else(|| song.song.and_then(|inner| inner.duration));

        let resp = PlaybackDetailsRequestedResponse {
            url,
            duration,
            cache_key: Some(cache_key),
            ..Default::default()
        };
        let own_offline_key = cache_keys::playback_offline(&namespace, &matched.id);
        if let Err(err) = set_cache_with_ttl(&own_offline_key, &resp, None) {
            error!(
                "Failed to save offline playback cache for {}: {:?}",
                matched.id, err
            );
        }
        if let Err(err) = set_cache_with_ttl(&fallback_key, &resp, None) {
            error!(
                "Failed to save fallback offline playback cache for {}: {:?}",
                fallback_key, err
            );
        }
        Ok(resp)
    }

    /// Resolves `extension://app.moosync.subsonic/...` stream and cover requests to redirect URLs.
    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let target = req
            .payload
            .and_then(|payload| {
                from_proto_struct::<JsonValue>(payload)
                    .ok()?
                    .get("url")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or(req.request_id);
        if target.is_empty() {
            return Err("No url or request_id provided".into());
        }

        let redirect_url = if let Some(cover_id) = target.strip_prefix(EXT_COVER_URL_PREFIX) {
            session
                .cover_art_url(cover_id, Some(COVER_SIZE_HIGH))
                .ok_or("Failed to build Subsonic cover URL")?
        } else {
            session
                .stream_url(strip_package_prefix(&target))
                .map_err(MoosyncError::String)?
        };

        Ok(CustomRequestResponse {
            mime_type: None,
            data: None,
            redirect_url: Some(redirect_url),
        })
    }

    /// Returns the authenticated Subsonic streaming URL for a Subsonic song.
    fn get_remote_url(&self, req: GetRemoteUrlRequest) -> MoosyncResult<GetRemoteUrlResponse> {
        let song = req.song.ok_or("No song provided")?;
        if !is_subsonic_song(&song) {
            return Err("Not a Subsonic song".into());
        }
        let raw_id = song_raw_id(&song).ok_or("Subsonic song is missing ID")?;
        let session = self.session.lock().unwrap();
        let url = session.stream_url(&raw_id).map_err(MoosyncError::String)?;
        Ok(GetRemoteUrlResponse { url })
    }

    /// Generates deduplicated recommendations from similar songs, top genres, random, and starred tracks.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let has_related = !req.related_songs.is_empty();
        let limit = resolve_recommendation_limit(req.limit);
        let opts = RecommendationOptions {
            exclude_song_ids: &req.exclude_song_ids,
            exclude_titles_artists: &req.exclude_titles_artists,
            limit,
        };

        let mut session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Err("Not connected to a Subsonic server".into());
        }

        let namespace = session.cache_namespace();
        let (cache_key, ttl_secs) = if has_related {
            (
                cache_keys::recommendations_history(
                    &namespace,
                    &history_fingerprint(&req.related_songs),
                ),
                RECS_HISTORY_CACHE_TTL_SECS,
            )
        } else {
            (
                cache_keys::recommendations_explore(&namespace),
                RECS_EXPLORE_CACHE_TTL_SECS,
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

        let per_seed_count = limit.min(15);
        populate_similar_seed_songs(&session, seed_source, per_seed_count, &mut collector);
        populate_fallback_songs(&mut session, per_seed_count, limit, &mut collector);

        let resp = RequestedRecommendationsResponse {
            songs: collector.into_songs(),
        };
        if !resp.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(ttl_secs));
        }
        Ok(resp)
    }

    /// Resolves cover artwork URLs for a song, album, or artist with caching and miss tracking.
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

        let (kind, key) = cover_cache_key(&item);
        let cache_key = cache_keys::cover_art(&session.cache_namespace(), kind, &key);
        if let Ok(Some(cached)) = get_cache::<RequestedCoverArtResponse>(&cache_key) {
            return Ok(cached);
        }
        if !self.attempted_cover_keys.lock().unwrap().insert(cache_key.clone()) {
            return Ok(RequestedCoverArtResponse {
                cover_urls: Vec::new(),
            });
        }

        let cover_urls = match item {
            Item::Song(song) => resolve_song_cover(&session, &song),
            Item::Album(album) => resolve_album_cover(&session, &album),
            Item::Artist(artist) => resolve_artist_cover(&session, &artist),
        };

        let resp = RequestedCoverArtResponse { cover_urls };
        if !resp.cover_urls.is_empty() {
            let _ = set_cache(&cache_key, &resp);
        }
        Ok(resp)
    }

    /// Fetches synced OpenSubsonic or classic Subsonic lyrics with caching and miss tracking.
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

        let title = song.song.as_ref().and_then(|s| s.title.as_deref());
        let artist = song.artists.first().and_then(|a| a.artist_name.as_deref());
        let key = if is_subsonic_song(&song) {
            song_raw_id(&song).unwrap_or_default()
        } else {
            format!("{}:{}", title.unwrap_or_default(), artist.unwrap_or_default())
        };
        let cache_key = cache_keys::lyrics(&session.cache_namespace(), &key);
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
            find_exact_song(&session, &song).map(|child| child.id)
        };

        let lyrics = session.fetch_lyrics(subsonic_song_id.as_deref(), artist, title);
        if let Some(ref found) = lyrics {
            let _ = set_cache(&cache_key, found);
        }
        Ok(RequestedLyricsResponse { lyrics })
    }

    /// Submits a playback scrobble to Subsonic for Subsonic tracks when scrobbling is enabled.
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

        let now_ms = unix_timestamp().ok().map(|ts| (ts as i64) * 1000);
        if let Err(err) = session.scrobble(&raw_id, now_ms, true) {
            warn!("Subsonic scrobble failed for {raw_id}: {err}");
        }
        Ok(())
    }
}
