//! TIDAL playback resolution, quality fallback, and offline playback caching.

use std::time::Duration;

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{duration_to_proto, is_online, unix_timestamp},
    cache::{get_cache, set_cache_with_ttl},
    error,
    types::{PlaybackDetailsRequestedRequest, PlaybackDetailsRequestedResponse, Timestamp},
};
use tidalrs::{AudioQuality, TrackDashPlaybackInfo};

use crate::TidalExtension;
use crate::cache_keys;
use crate::config::{audio_quality_label, fallback_playback_enabled, load_audio_quality};
use crate::matching::parse_track_id;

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

fn extract_manifest_url(info: &TrackDashPlaybackInfo, quality: AudioQuality) -> Option<String> {
    if quality != AudioQuality::HiResLossless
        && info.manifest_mime_type.eq_ignore_ascii_case(BTS_MIME_TYPE)
        && let Ok(raw) = info.unpack_manifest()
        && let Ok(bts) = serde_json::from_str::<tidalrs::BtsManifest>(&raw)
        && let Some(url) = bts.urls.first().filter(|u| !u.trim().is_empty())
    {
        return Some(url.trim().to_string());
    }
    if info.manifest_mime_type.eq_ignore_ascii_case(DASH_MIME_TYPE)
        && !info.manifest.trim().is_empty()
    {
        return Some(format!(
            "data:application/dash+xml;base64,{}",
            info.manifest.trim()
        ));
    }
    None
}

impl TidalExtension {
    pub(crate) fn resolve_playback_details(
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
            seconds: unix_timestamp().unwrap_or(0) as i64 + PLAYBACK_EXPIRY_SECS,
            nanos: 0,
        });

        for &quality in quality_fallback_chain(preferred_quality) {
            let manifest_res = {
                let client = self.client.lock().unwrap();
                block_on(client.track_dash_playback_info(track_id, quality))
            };
            if let Ok(info) = manifest_res
                && let Some(url) = extract_manifest_url(&info, quality)
            {
                let resp = PlaybackDetailsRequestedResponse {
                    url,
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

        if let Some(cached) = load_offline_playback(&track_offline_key)
            .or_else(|| (!is_own).then(|| load_offline_playback(&fallback_key)).flatten())
        {
            return Ok(cached);
        }
        Err("No playable stream manifest returned by TIDAL".into())
    }
}
