//! TIDAL v1 lyrics fetching (synced LRC `subtitles` preferred, plain `lyrics` fallback).

use moosync_edk::{MoosyncResult, api::parse_lrc, types::Lyrics};
use serde::Deserialize;

use crate::extra_api::{API_BASE, tidal_get_json};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TidalLyricsResponse {
    lyrics: Option<String>,
    subtitles: Option<String>,
}

pub fn fetch_track_lyrics(
    access_token: &str,
    country_code: &str,
    track_id: u64,
) -> MoosyncResult<Option<Lyrics>> {
    let url = format!("{API_BASE}/tracks/{track_id}/lyrics?countryCode={country_code}");
    let Some(body) = tidal_get_json::<TidalLyricsResponse>(&url, access_token, "lyrics")? else {
        return Ok(None);
    };

    for candidate in [body.subtitles.as_deref(), body.lyrics.as_deref()] {
        if let Some(text) = candidate.filter(|s| !s.trim().is_empty())
            && let Ok(parsed) = parse_lrc(text)
            && !parsed.lines.is_empty()
        {
            return Ok(Some(parsed));
        }
    }

    Ok(None)
}
