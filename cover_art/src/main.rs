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

use std::{collections::HashSet, sync::Mutex};

use moosync_edk::{
    MoosyncResult,
    api::{Provider, get_cache, set_cache},
    handler::register_extension,
    http::{HttpRequest, request},
    impl_default_traits, info,
    types::{
        Album, Artist, RequestedCoverArtRequest, RequestedCoverArtResponse, Song,
        requested_cover_art_request::Item,
    },
};
use serde::{Deserialize, de::DeserializeOwned};
use url::Url;

mod cache_keys;

struct CoverArtExtension {
    attempted_keys: Mutex<HashSet<String>>,
}

impl_default_traits!(
    CoverArtExtension: PlayerProvider,
    PlayerEvents,
    PreferenceEvents,
    DatabaseEvents,
    Accounts,
    ContextMenu,
);

#[derive(Deserialize, Debug)]
struct DeezerCover {
    cover_xl: Option<String>,
    cover_big: Option<String>,
    cover_medium: Option<String>,
}

impl DeezerCover {
    fn best_url(self) -> Option<String> {
        self.cover_xl.or(self.cover_big).or(self.cover_medium)
    }
}

#[derive(Deserialize, Debug)]
struct DeezerSongItem {
    album: Option<DeezerCover>,
}

#[derive(Deserialize, Debug)]
struct DeezerListResponse<T> {
    data: Vec<T>,
}

#[derive(Deserialize, Debug)]
struct DeezerArtistItem {
    picture_xl: Option<String>,
    picture_big: Option<String>,
    picture_medium: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ItunesResultItem {
    #[serde(rename = "artworkUrl100")]
    artwork_url_100: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ItunesSearchResponse {
    results: Vec<ItunesResultItem>,
}

#[derive(Deserialize, Debug)]
struct MusicBrainzReleaseItem {
    id: String,
}

#[derive(Deserialize, Debug)]
struct MusicBrainzSearchResponse {
    releases: Vec<MusicBrainzReleaseItem>,
}

fn fetch_json<T: DeserializeOwned>(
    base: &str,
    params: &[(&str, &str)],
    user_agent: Option<&str>,
    label: &str,
) -> Option<T> {
    let mut url = Url::parse(base).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    info!("Querying {label}: {url}");
    let mut req = HttpRequest::get(url.as_str());
    if let Some(ua) = user_agent {
        req = req.header("User-Agent", ua);
    }
    let resp = request(&req).ok()?;
    if !resp.is_success() {
        return None;
    }
    resp.json().ok()
}

fn push_itunes_artwork(resp: ItunesSearchResponse, urls: &mut Vec<String>) {
    for item in resp.results {
        if let Some(artwork_100) = item.artwork_url_100 {
            urls.push(artwork_100.replace("100x100bb", "1000x1000bb"));
            urls.push(artwork_100);
        }
    }
}

impl CoverArtExtension {
    #[tracing::instrument(level = "debug", skip_all)]
    fn fetch_song_covers(&self, song: &Song, urls: &mut Vec<String>) {
        let Some(title) = song
            .song
            .as_ref()
            .and_then(|s| s.title.as_deref())
            .filter(|t| !t.is_empty())
        else {
            return;
        };
        let artist_name = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or_default();
        let query = format!("{title} {artist_name}");
        let trimmed = query.trim();

        if let Some(parsed) = fetch_json::<DeezerListResponse<DeezerSongItem>>(
            "https://api.deezer.com/search",
            &[("q", trimmed), ("limit", "3")],
            None,
            "Deezer song cover",
        ) {
            for item in parsed.data {
                if let Some(url) = item.album.and_then(DeezerCover::best_url) {
                    urls.push(url);
                }
            }
        }

        if let Some(parsed) = fetch_json::<ItunesSearchResponse>(
            "https://itunes.apple.com/search",
            &[("term", trimmed), ("entity", "musicTrack"), ("limit", "3")],
            None,
            "iTunes song cover",
        ) {
            push_itunes_artwork(parsed, urls);
        }
    }

    #[tracing::instrument(level = "debug", skip_all)]
    fn fetch_album_covers(&self, album: &Album, urls: &mut Vec<String>) {
        let Some(name) = album.album_name.as_deref().filter(|n| !n.is_empty()) else {
            return;
        };
        let artist = album.album_artist.as_deref().unwrap_or_default();
        let query = format!("{name} {artist}");
        let trimmed = query.trim();

        if let Some(parsed) = fetch_json::<DeezerListResponse<DeezerCover>>(
            "https://api.deezer.com/search/album",
            &[("q", trimmed), ("limit", "3")],
            None,
            "Deezer album cover",
        ) {
            for item in parsed.data {
                if let Some(url) = item.best_url() {
                    urls.push(url);
                }
            }
        }

        if let Some(parsed) = fetch_json::<ItunesSearchResponse>(
            "https://itunes.apple.com/search",
            &[("term", trimmed), ("entity", "album"), ("limit", "3")],
            None,
            "iTunes album cover",
        ) {
            push_itunes_artwork(parsed, urls);
        }

        let mb_query = format!("release:\"{name}\" AND artist:\"{artist}\"");
        if let Some(parsed) = fetch_json::<MusicBrainzSearchResponse>(
            "https://musicbrainz.org/ws/2/release/",
            &[("query", mb_query.trim()), ("fmt", "json"), ("limit", "3")],
            Some("Moosync/1.0 ( support@moosync.app )"),
            "MusicBrainz album cover",
        ) {
            for item in parsed.releases {
                urls.push(format!(
                    "https://coverartarchive.org/release/{}/front-500",
                    item.id
                ));
                urls.push(format!(
                    "https://coverartarchive.org/release/{}/front",
                    item.id
                ));
            }
        }
    }

    #[tracing::instrument(level = "debug", skip_all)]
    fn fetch_artist_covers(&self, artist: &Artist, urls: &mut Vec<String>) {
        let Some(name) = artist.artist_name.as_deref().filter(|n| !n.is_empty()) else {
            return;
        };
        if let Some(parsed) = fetch_json::<DeezerListResponse<DeezerArtistItem>>(
            "https://api.deezer.com/search/artist",
            &[("q", name.trim()), ("limit", "3")],
            None,
            "Deezer artist picture",
        ) {
            for item in parsed.data {
                if let Some(url) = item
                    .picture_xl
                    .or(item.picture_big)
                    .or(item.picture_medium)
                {
                    urls.push(url);
                }
            }
        }
    }
}

impl Provider for CoverArtExtension {
    #[tracing::instrument(level = "debug", skip_all)]
    fn requested_cover_art(
        &self,
        req: RequestedCoverArtRequest,
    ) -> MoosyncResult<RequestedCoverArtResponse> {
        let cache_key = match &req.item {
            Some(Item::Song(song)) => {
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
                Some(cache_keys::song(title, artist))
            }
            Some(Item::Album(album)) => {
                let name = album.album_name.as_deref().unwrap_or_default();
                let artist = album.album_artist.as_deref().unwrap_or_default();
                Some(cache_keys::album(name, artist))
            }
            Some(Item::Artist(artist)) => {
                let name = artist.artist_name.as_deref().unwrap_or_default();
                Some(cache_keys::artist(name))
            }
            None => None,
        };

        if let Some(ref key) = cache_key {
            if let Ok(Some(cached)) = get_cache::<RequestedCoverArtResponse>(key) {
                return Ok(cached);
            }
            if !self.attempted_keys.lock().unwrap().insert(key.clone()) {
                return Ok(RequestedCoverArtResponse {
                    cover_urls: Vec::new(),
                });
            }
        }

        let mut urls = Vec::new();
        match req.item {
            Some(Item::Song(song)) => self.fetch_song_covers(&song, &mut urls),
            Some(Item::Album(album)) => self.fetch_album_covers(&album, &mut urls),
            Some(Item::Artist(artist)) => self.fetch_artist_covers(&artist, &mut urls),
            None => {}
        }

        let resp = RequestedCoverArtResponse { cover_urls: urls };
        if let Some(ref key) = cache_key
            && !resp.cover_urls.is_empty()
        {
            let _ = set_cache(key, &resp);
        }

        Ok(resp)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    let extension = CoverArtExtension {
        attempted_keys: Mutex::new(HashSet::new()),
    };
    let _ = register_extension(Box::new(extension));
}

fn main() {}
