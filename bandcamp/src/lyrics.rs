//! Bandcamp lyrics fetching via tralbum_details JSON with HTML `.lyricsText` fallback.

use moosync_edk::{
    MoosyncResult,
    api::parse_lrc,
    http::{HttpRequest, request},
    types::Lyrics,
};

use crate::fan_api::{USER_AGENT, fetch_tralbum_raw_json};
use crate::lyrics_parser::{extract_lyrics_from_html, extract_lyrics_from_tralbum_json};

pub fn fetch_track_lyrics(
    identity: Option<&str>,
    band_id: u64,
    tralbum_type: char,
    tralbum_id: u64,
    track_id: u64,
    track_page_url: Option<&str>,
) -> MoosyncResult<Option<Lyrics>> {
    if let Ok(raw_json) = fetch_tralbum_raw_json(identity, band_id, tralbum_type, tralbum_id)
        && let Some(text) = extract_lyrics_from_tralbum_json(&raw_json, Some(track_id))
        && let Ok(parsed) = parse_lrc(&text)
        && !parsed.lines.is_empty()
    {
        return Ok(Some(parsed));
    }

    if let Some(url) = track_page_url.filter(|u| !u.is_empty()) {
        let req = HttpRequest::get(url).header("User-Agent", USER_AGENT);
        if let Ok(resp) = request(&req)
            && resp.is_success()
            && let Ok(html) = resp.text()
            && let Some(text) = extract_lyrics_from_html(&html)
            && let Ok(parsed) = parse_lrc(&text)
            && !parsed.lines.is_empty()
        {
            return Ok(Some(parsed));
        }
    }

    Ok(None)
}
