//! Bandcamp playback resolution and offline playback caching.

use std::time::Duration;

use moosync_edk::{
    MoosyncResult,
    api::{duration_to_proto, is_online, unix_timestamp},
    cache::{get_cache, set_cache_with_ttl},
    error,
    types::{PlaybackDetailsRequestedRequest, PlaybackDetailsRequestedResponse, Timestamp},
};
use url::Url;

use crate::BandcampExtension;
use crate::cache_keys;
use crate::config::fallback_playback_enabled;
use crate::matching::parse_track_id;

const DEFAULT_STREAM_EXPIRY_SECS: i64 = 3600;

fn save_offline_playback(key: &str, resp: &PlaybackDetailsRequestedResponse) {
    let offline = PlaybackDetailsRequestedResponse {
        url: resp.url.clone(),
        duration: resp.duration.clone(),
        decryption_key: None,
        expires_at: None,
        cache_key: resp.cache_key.clone(),
    };
    if let Err(err) = set_cache_with_ttl(key, &offline, None) {
        error!("Failed to save offline playback cache for {key}: {err:?}");
    }
}

fn load_offline_playback(key: &str) -> Option<PlaybackDetailsRequestedResponse> {
    get_cache::<PlaybackDetailsRequestedResponse>(key)
        .ok()
        .flatten()
        .filter(|r| !r.url.is_empty())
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
    let now = unix_timestamp().unwrap_or(0) as i64;
    (now > 0).then_some(Timestamp {
        seconds: now + DEFAULT_STREAM_EXPIRY_SECS,
        nanos: 0,
    })
}

impl BandcampExtension {
    pub(crate) fn resolve_playback_details(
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
        let offline_lookup_key = own_track_id
            .as_deref()
            .map(cache_keys::playback_offline)
            .unwrap_or_else(|| fallback_key.clone());

        if !is_online() {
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
        let expires_at = parse_stream_expiry(&stream_url);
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
}
