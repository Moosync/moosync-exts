//! Pure HTML/JSON lyrics extraction helpers for Bandcamp tracks.

use std::sync::LazyLock;

use scraper::{Html, Selector};
use serde_json::Value;

static LYRICS_SELECTOR: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("div.lyricsText, div.tralbumData.lyricsText").expect("valid lyrics selector")
});

/// Extracts track lyrics from a `mobile/25/tralbum_details` JSON payload by `track_id`.
pub fn extract_lyrics_from_tralbum_json(json_str: &str, track_id: Option<u64>) -> Option<String> {
    let parsed: Value = serde_json::from_str(json_str).ok()?;
    let tracks = parsed.get("tracks")?.as_array()?;
    for track in tracks {
        let id = track.get("track_id").and_then(Value::as_u64);
        let id_matches = track_id.is_none() || id == track_id;
        if id_matches {
            if let Some(text) = track.get("lyrics").and_then(Value::as_str) {
                let cleaned = normalize_lyrics_text(text);
                if !cleaned.is_empty() {
                    return Some(cleaned);
                }
            }
        }
    }
    None
}

/// Extracts artist-authored lyrics from a Bandcamp track HTML page (`.lyricsText`).
pub fn extract_lyrics_from_html(html: &str) -> Option<String> {
    let normalized = html
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n");
    let document = Html::parse_document(&normalized);
    let mut parts = Vec::new();
    for element in document.select(&LYRICS_SELECTOR) {
        let text: String = element.text().collect();
        let cleaned = normalize_lyrics_text(&text);
        if !cleaned.is_empty() {
            parts.push(cleaned);
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("\n\n"))
}

/// Trims line endings and collapses excess trailing whitespace from raw Bandcamp lyrics.
pub fn normalize_lyrics_text(raw: &str) -> String {
    raw.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}
