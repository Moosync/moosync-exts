//! Bandcamp lyrics fetching via tralbum_details JSON with HTML `.lyricsText` fallback.

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    types::{LyricLine, Lyrics},
};
use reqwest::Client;

use crate::fan_api::fetch_tralbum_raw_json;
use crate::lyrics_parser::{extract_lyrics_from_html, extract_lyrics_from_tralbum_json};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";

fn text_to_plain_lyrics(text: &str) -> Option<Lyrics> {
    let lines: Vec<LyricLine> = text
        .lines()
        .map(|line| LyricLine {
            text: line.to_string(),
            time_ms: 0,
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(Lyrics {
        lines,
        is_synced: false,
        offset: None,
    })
}

pub fn fetch_track_lyrics(
    client: &Client,
    identity: Option<&str>,
    band_id: u64,
    tralbum_type: char,
    tralbum_id: u64,
    track_id: u64,
    track_page_url: Option<&str>,
) -> MoosyncResult<Option<Lyrics>> {
    if let Ok(raw_json) = fetch_tralbum_raw_json(client, identity, band_id, tralbum_type, tralbum_id)
        && let Some(text) = extract_lyrics_from_tralbum_json(&raw_json, Some(track_id))
    {
        return Ok(text_to_plain_lyrics(&text));
    }

    if let Some(url) = track_page_url.filter(|u| !u.is_empty())
        && let Ok(resp) = block_on(client.get(url).header("User-Agent", USER_AGENT).send())
        && resp.status().is_success()
        && let Ok(html) = block_on(resp.text())
        && let Some(text) = extract_lyrics_from_html(&html)
    {
        return Ok(text_to_plain_lyrics(&text));
    }

    Ok(None)
}
