//! TIDAL v1 lyrics fetching (synced LRC `subtitles` preferred, plain `lyrics` fallback).

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::parse_lrc,
    types::{LyricLine, Lyrics},
};
use reqwest::Client;
use serde::Deserialize;

const API_BASE: &str = "https://api.tidal.com/v1";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TidalLyricsResponse {
    lyrics: Option<String>,
    subtitles: Option<String>,
}

pub fn fetch_track_lyrics(
    client: &Client,
    access_token: &str,
    country_code: &str,
    track_id: u64,
) -> MoosyncResult<Option<Lyrics>> {
    let url = format!("{API_BASE}/tracks/{track_id}/lyrics?countryCode={country_code}");
    let resp = block_on(
        client
            .get(&url)
            .bearer_auth(access_token)
            .send(),
    )
    .map_err(|e| format!("TIDAL lyrics request failed: {e}"))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let body = block_on(resp.json::<TidalLyricsResponse>())
        .map_err(|e| format!("Invalid TIDAL lyrics JSON: {e}"))?;

    if let Some(subtitles) = body.subtitles.as_deref().filter(|s| !s.trim().is_empty())
        && let Ok(parsed) = parse_lrc(subtitles)
        && !parsed.lines.is_empty()
    {
        return Ok(Some(parsed));
    }

    if let Some(plain) = body.lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
        let lines: Vec<LyricLine> = plain
            .lines()
            .map(|line| LyricLine {
                text: line.trim_end().to_string(),
                time_ms: 0,
            })
            .collect();
        if !lines.is_empty() {
            return Ok(Some(Lyrics {
                lines,
                is_synced: false,
                offset: None,
            }));
        }
    }

    Ok(None)
}
