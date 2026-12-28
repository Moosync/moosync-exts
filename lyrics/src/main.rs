// Moosync
// Copyright (C) 2024, 2025  Moosync <support@moosync.app>
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.

use std::sync::LazyLock;

use moosync_edk::{
    MoosyncResult,
    api::{Provider, get_cache, parse_lrc, set_cache},
    handler::register_extension,
    http::{HttpRequest, request},
    impl_default_traits, info,
    types::{Lyrics, RequestedLyricsRequest, RequestedLyricsResponse, Song},
};
use scraper::{Html, Selector};
use serde::Deserialize;
use url::Url;

mod cache_keys;

static GENIUS_LYRICS_SELECTOR: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("div[data-lyrics-container='true']").expect("valid genius lyrics selector")
});

struct LyricsExtension;

impl_default_traits!(
    LyricsExtension: PlayerProvider,
    PlayerEvents,
    PreferenceEvents,
    DatabaseEvents,
    Accounts,
    ContextMenu,
);

#[derive(Deserialize, Debug)]
struct LrclibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

#[derive(Deserialize, Debug)]
struct GeniusSearchHit {
    result: GeniusSearchResult,
}

#[derive(Deserialize, Debug)]
struct GeniusSearchResult {
    url: String,
}

#[derive(Deserialize, Debug)]
struct GeniusSearchResponse {
    response: GeniusSearchResponseBody,
}

#[derive(Deserialize, Debug)]
struct GeniusSearchResponseBody {
    hits: Vec<GeniusSearchHit>,
}

#[tracing::instrument(level = "debug", skip_all)]
fn extract_genius_lyrics(html: &str) -> String {
    let cleaned = html.replace("<br/>", "\n").replace("<br>", "\n");
    let document = Html::parse_document(&cleaned);

    let mut output = String::new();
    for container in document.select(&GENIUS_LYRICS_SELECTOR) {
        for text in container.text() {
            output.push_str(text);
        }
        output.push('\n');
    }
    output
}

impl LyricsExtension {
    #[tracing::instrument(level = "debug", skip_all)]
    fn fetch_lrclib(&self, song: &Song) -> MoosyncResult<Option<Lyrics>> {
        let Some(inner) = &song.song else {
            return Ok(None);
        };
        let Some(title) = inner.title.as_deref().filter(|t| !t.is_empty()) else {
            return Ok(None);
        };

        let artist_name = song
            .artists
            .first()
            .and_then(|artist| artist.artist_name.as_deref())
            .unwrap_or_default();
        let album_name = song
            .album
            .as_ref()
            .and_then(|album| album.album_name.as_deref())
            .unwrap_or_default();

        let Ok(mut url) = Url::parse("https://lrclib.net/api/get") else {
            return Ok(None);
        };
        url.query_pairs_mut()
            .append_pair("track_name", title)
            .append_pair("artist_name", artist_name)
            .append_pair("album_name", album_name);

        if let Some(duration) = &inner.duration
            && duration.seconds > 0
        {
            url.query_pairs_mut()
                .append_pair("duration", &duration.seconds.to_string());
        }

        info!("Querying LRCLIB: {url}");
        let req = HttpRequest::get(url.as_str()).header("User-Agent", "Moosync/1.0");
        let Ok(resp) = request(&req) else {
            return Ok(None);
        };
        if !resp.is_success() {
            return Ok(None);
        }

        let Ok(data) = resp.json::<LrclibResponse>() else {
            return Ok(None);
        };

        for candidate in [data.synced_lyrics, data.plain_lyrics].into_iter().flatten() {
            if let Ok(parsed) = parse_lrc(&candidate)
                && !parsed.lines.is_empty()
            {
                return Ok(Some(parsed));
            }
        }

        Ok(None)
    }

    #[tracing::instrument(level = "debug", skip_all)]
    fn fetch_genius(&self, song: &Song) -> MoosyncResult<Option<Lyrics>> {
        let Some(title) = song
            .song
            .as_ref()
            .and_then(|s| s.title.as_deref())
            .filter(|t| !t.is_empty())
        else {
            return Ok(None);
        };

        let artist_name = song
            .artists
            .first()
            .and_then(|artist| artist.artist_name.as_deref())
            .unwrap_or_default();

        let Ok(mut search_url) = Url::parse("https://api.genius.com/search") else {
            return Ok(None);
        };
        search_url
            .query_pairs_mut()
            .append_pair("q", &format!("{artist_name} {title}"));

        info!("Querying Genius API: {search_url}");
        let search_req = HttpRequest::get(search_url.as_str()).header("User-Agent", "Moosync/1.0");
        let Ok(search_resp) = request(&search_req) else {
            return Ok(None);
        };
        if !search_resp.is_success() {
            return Ok(None);
        }

        let Ok(search_response) = search_resp.json::<GeniusSearchResponse>() else {
            return Ok(None);
        };

        let Some(first_hit) = search_response.response.hits.first() else {
            return Ok(None);
        };
        let song_page_url = &first_hit.result.url;
        if song_page_url.is_empty() {
            return Ok(None);
        }

        let page_req =
            HttpRequest::get(song_page_url).header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64)");
        let Ok(page_resp) = request(&page_req) else {
            return Ok(None);
        };
        if !page_resp.is_success() {
            return Ok(None);
        }

        let Ok(html_content) = page_resp.text() else {
            return Ok(None);
        };

        let extracted_lyrics = extract_genius_lyrics(&html_content);
        if !extracted_lyrics.is_empty()
            && let Ok(parsed) = parse_lrc(&extracted_lyrics)
            && !parsed.lines.is_empty()
        {
            return Ok(Some(parsed));
        }

        Ok(None)
    }
}

impl Provider for LyricsExtension {
    #[tracing::instrument(level = "debug", skip_all)]
    fn requested_lyrics(
        &self,
        req: RequestedLyricsRequest,
    ) -> MoosyncResult<RequestedLyricsResponse> {
        let Some(song) = req.song else {
            return Ok(RequestedLyricsResponse { lyrics: None });
        };

        let cache_key = if let Some(id) = song
            .song
            .as_ref()
            .and_then(|s| s.id.as_deref())
            .filter(|id| !id.is_empty())
        {
            cache_keys::by_id(id)
        } else {
            let title = song
                .song
                .as_ref()
                .and_then(|s| s.title.as_deref())
                .unwrap_or_default();
            let artist = song
                .artists
                .first()
                .and_then(|a| a.artist_name.as_deref())
                .unwrap_or_default();
            cache_keys::by_track(title, artist)
        };

        if let Ok(Some(cached)) = get_cache::<Lyrics>(&cache_key) {
            return Ok(RequestedLyricsResponse {
                lyrics: Some(cached),
            });
        }

        let lyrics = self
            .fetch_lrclib(&song)
            .ok()
            .flatten()
            .or_else(|| self.fetch_genius(&song).ok().flatten());

        if let Some(ref l) = lyrics {
            let _ = set_cache(&cache_key, l);
        }

        Ok(RequestedLyricsResponse { lyrics })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    let _ = register_extension(Box::new(LyricsExtension));
}

fn main() {}
