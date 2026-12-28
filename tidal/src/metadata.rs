//! TIDAL cover art and lyrics resolution.

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    cache::{get_cache, set_cache_with_ttl},
    types::{
        RequestedCoverArtRequest, RequestedCoverArtResponse, RequestedLyricsRequest,
        RequestedLyricsResponse, requested_cover_art_request::Item as CoverItem,
    },
    warn,
};
use tidalrs::SearchQuery;

use crate::TidalExtension;
use crate::cache_keys::{self, COVER_ART_CACHE_TTL_SECS, LYRICS_CACHE_TTL_SECS};
use crate::config::cross_provider_metadata_enabled;
use crate::lyrics::fetch_track_lyrics;
use crate::mapper::image_uuid_url;
use crate::matching::{parse_album_id, parse_artist_id, parse_track_id};

impl TidalExtension {
    pub(crate) fn resolve_cover_art(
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
        if !self.state.lock().unwrap().attempted_covers.insert(cache_key.clone()) {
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

    pub(crate) fn resolve_lyrics(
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
        let lyrics = match fetch_track_lyrics(&token, &country, track_id) {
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
