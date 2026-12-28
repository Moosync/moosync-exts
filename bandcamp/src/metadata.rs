//! Bandcamp cover art and lyrics resolution.

use bandcamp::{ImageResolution, SearchResultItem};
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

use crate::BandcampExtension;
use crate::cache_keys::{self, COVER_ART_CACHE_TTL_SECS, LYRICS_CACHE_TTL_SECS};
use crate::config::cross_provider_metadata_enabled;
use crate::lyrics::fetch_track_lyrics;
use crate::mapper::{bc_album_cover_high, bc_album_cover_low};
use crate::matching::{parse_album_id, parse_artist_id, parse_track_id};

impl BandcampExtension {
    pub(crate) fn resolve_cover_art(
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
        if !self.state.lock().unwrap().attempted_covers.insert(cache_key.clone()) {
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
                    if let Ok(bc_album) =
                        self.fetch_tralbum(album_ref.band_id, 'a', album_ref.album_id)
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
                                && let Some(url) =
                                    a.image.get_with_resolution(ImageResolution::Px1200)
                            {
                                cover_urls.push(url);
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
                        && let Some(url) =
                            bc_artist.image.get_with_resolution(ImageResolution::Px1200)
                    {
                        cover_urls.push(url);
                    }
                } else if cross_provider_metadata_enabled()
                    && let Some(name) = artist.artist_name.as_deref()
                    && let Ok(results) = block_on(bandcamp::search(name.trim()))
                {
                    for res in results {
                        if let SearchResultItem::Artist(a) = res
                            && let Some(url) =
                                a.image.get_with_resolution(ImageResolution::Px1200)
                        {
                            cover_urls.push(url);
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

        let identity = self.state.lock().unwrap().cookie.clone();
        let track_url = song.song.as_ref().and_then(|s| s.url.as_deref());
        let lyrics = match fetch_track_lyrics(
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
