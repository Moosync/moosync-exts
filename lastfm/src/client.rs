//! Last.fm HTTP API client for authentication, scrobbling, and recommendation reads.

use core::fmt;
use std::collections::BTreeMap;

use md5::{Digest, Md5};
use moosync_edk::{
    MoosyncResult, api, error, http, info,
    serde::{Deserialize, Serialize, de::DeserializeOwned},
    serde_json::Value,
    types::Song,
};
use url::{Url, form_urlencoded};

use crate::recommendations::{map_lastfm_track, select_best_cover_url};

const BASE_URL: &str = "https://ws.audioscrobbler.com/2.0";

#[derive(Debug, Serialize, Deserialize)]
#[serde(crate = "moosync_edk::serde")]
struct GetSessionResponse {
    pub session: Session,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(crate = "moosync_edk::serde")]
pub struct Session {
    pub name: String,
    pub key: String,
}

#[derive(Debug, Default)]
pub struct Client {
    api_key: String,
    secret: String,
    session: Option<Session>,
}

#[derive(Debug, Default)]
struct ScrobbleData {
    artist: String,
    track: String,
    timestamp: u64,
    sk: String,
    album: Option<String>,
    mbid: Option<String>,
    duration: Option<f64>,
    album_artist: Option<String>,
}

enum ApiMethod {
    GetSession(String),
    Scrobble(ScrobbleData),
    UpdateNowPlaying(ScrobbleData),
}

impl fmt::Display for ApiMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            ApiMethod::GetSession(_) => "auth.getSession",
            ApiMethod::Scrobble(_) => "track.scrobble",
            ApiMethod::UpdateNowPlaying(_) => "track.updateNowPlaying",
        };
        write!(f, "{name}")
    }
}

fn extract_token(callback: &str) -> Option<String> {
    let query = Url::parse(callback)
        .ok()
        .and_then(|u| u.query().map(str::to_string))
        .or_else(|| callback.split_once('?').map(|(_, q)| q.to_string()))
        .or_else(|| callback.strip_prefix('&').map(str::to_string))?;

    form_urlencoded::parse(query.as_bytes())
        .find(|(k, v)| k.eq_ignore_ascii_case("token") && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}

/// Normalizes a Last.fm JSON field that may be either an array or a single object.
fn extract_value_items(value: Option<&Value>) -> Vec<&Value> {
    match value {
        Some(Value::Array(items)) => items.iter().collect(),
        Some(obj @ Value::Object(_)) => vec![obj],
        _ => Vec::new(),
    }
}

/// Parses a Last.fm track duration field encoded as either a number or numeric string.
fn parse_duration_secs(value: Option<&Value>) -> Option<u64> {
    match value {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

/// Parses a Last.fm JSON track object into a Moosync `Song` if title and artist exist.
fn parse_track_value(item: &Value) -> Option<Song> {
    let title = item.get("name")?.as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let artist_val = item.get("artist");
    let artist_name = artist_val
        .and_then(|a| a.get("name").and_then(Value::as_str).or_else(|| a.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let artist_mbid = artist_val
        .and_then(|a| a.get("mbid").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let mbid = item
        .get("mbid")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let url = item
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let duration_secs = parse_duration_secs(item.get("duration"));
    let cover_url = item
        .get("image")
        .and_then(Value::as_array)
        .and_then(|images| {
            select_best_cover_url(images.iter().filter_map(|img| {
                let size = img.get("size").and_then(Value::as_str).unwrap_or("");
                let text = img.get("#text").and_then(Value::as_str)?;
                Some((size, text))
            }))
        });

    Some(map_lastfm_track(
        title.to_string(),
        artist_name,
        artist_mbid,
        mbid,
        url,
        duration_secs,
        cover_url,
    ))
}

impl Client {
    pub fn new(api_key: impl Into<String>, secret: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            secret: secret.into(),
            session: None,
        }
    }

    fn get_method<T: DeserializeOwned>(&self, method: ApiMethod) -> MoosyncResult<T> {
        let http_method = match method {
            ApiMethod::GetSession(_) => "GET",
            ApiMethod::UpdateNowPlaying(_) | ApiMethod::Scrobble(_) => "POST",
        };

        let mut params = BTreeMap::new();
        params.insert("method".to_string(), method.to_string());
        params.insert("api_key".to_string(), self.api_key.clone());
        params.insert("format".to_string(), "json".to_string());

        match method {
            ApiMethod::GetSession(token) => {
                params.insert("token".to_string(), token);
            }
            ApiMethod::UpdateNowPlaying(data) | ApiMethod::Scrobble(data) => {
                params.insert("artist".to_string(), data.artist);
                params.insert("track".to_string(), data.track);
                params.insert("timestamp".to_string(), data.timestamp.to_string());
                params.insert("album".to_string(), data.album.unwrap_or_default());
                params.insert("mbid".to_string(), data.mbid.unwrap_or_default());
                params.insert(
                    "albumArtist".to_string(),
                    data.album_artist.unwrap_or_default(),
                );
                params.insert(
                    "duration".to_string(),
                    data.duration.unwrap_or_default().to_string(),
                );
                params.insert("sk".to_string(), data.sk);
            }
        }

        params.retain(|_, v| !v.is_empty());

        let sig = self.get_sig(&params);
        params.insert("api_sig".to_string(), sig);

        let mut url = Url::parse(BASE_URL).map_err(|e| format!("Invalid Last.fm base URL: {e}"))?;
        let body = if http_method == "GET" {
            url.query_pairs_mut().extend_pairs(&params);
            None
        } else {
            let mut serializer = form_urlencoded::Serializer::new(String::new());
            serializer.extend_pairs(&params);
            Some(serializer.finish())
        };

        info!("Calling URL {}", url);
        let mut request = http::HttpRequest::new(url.to_string())
            .method(http_method)
            .header("Content-Type", "application/x-www-form-urlencoded");
        if let Some(b) = body {
            request = request.body(b.into_bytes());
        }

        let resp = http::request(&request)?;
        if !resp.is_success() {
            return Err(format!(
                "Error calling lastfm API: status {} {}",
                resp.status_code, resp.status_text
            )
            .into());
        }

        resp.json::<T>()
            .map_err(|e| format!("Failed to parse response: {e}").into())
    }

    /// Calls an unsigned Last.fm read endpoint using `api_key` and `format=json`.
    fn get_public_json(&self, method: &str, extra_params: &[(&str, &str)]) -> MoosyncResult<Value> {
        let mut url = Url::parse(BASE_URL).map_err(|e| format!("Invalid Last.fm base URL: {e}"))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("method", method);
            pairs.append_pair("api_key", &self.api_key);
            pairs.append_pair("format", "json");
            for (key, value) in extra_params {
                if !value.trim().is_empty() {
                    pairs.append_pair(key, value);
                }
            }
        }

        let request = http::HttpRequest::get(url.to_string());
        let resp = http::request(&request)?;
        if !resp.is_success() {
            return Err(format!(
                "Error calling lastfm {method}: status {} {}",
                resp.status_code, resp.status_text
            )
            .into());
        }
        let json = resp
            .json::<Value>()
            .map_err(|e| format!("Failed to parse lastfm {method} response: {e}"))?;
        if let Some(error_code) = json.get("error") {
            let message = json
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            return Err(format!("Last.fm {method} API error {error_code}: {message}").into());
        }
        Ok(json)
    }

    /// Fetches similar tracks for `(artist, track)` via `track.getSimilar`.
    pub fn get_similar_tracks(
        &self,
        artist: &str,
        track: &str,
        limit: usize,
    ) -> MoosyncResult<Vec<Song>> {
        let limit_str = limit.to_string();
        let json = self.get_public_json(
            "track.getSimilar",
            &[
                ("artist", artist),
                ("track", track),
                ("autocorrect", "1"),
                ("limit", &limit_str),
            ],
        )?;
        let items = extract_value_items(json.get("similartracks").and_then(|s| s.get("track")));
        Ok(items.into_iter().filter_map(parse_track_value).collect())
    }

    /// Fetches similar artist names for `artist` via `artist.getSimilar`.
    pub fn get_similar_artists(&self, artist: &str, limit: usize) -> MoosyncResult<Vec<String>> {
        let limit_str = limit.to_string();
        let json = self.get_public_json(
            "artist.getSimilar",
            &[
                ("artist", artist),
                ("autocorrect", "1"),
                ("limit", &limit_str),
            ],
        )?;
        let items = extract_value_items(json.get("similarartists").and_then(|s| s.get("artist")));
        Ok(items
            .into_iter()
            .filter_map(|item| item.get("name").and_then(Value::as_str))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .collect())
    }

    /// Fetches top tracks for `artist` via `artist.getTopTracks`.
    pub fn get_artist_top_tracks(&self, artist: &str, limit: usize) -> MoosyncResult<Vec<Song>> {
        let limit_str = limit.to_string();
        let json = self.get_public_json(
            "artist.getTopTracks",
            &[
                ("artist", artist),
                ("autocorrect", "1"),
                ("limit", &limit_str),
            ],
        )?;
        let items = extract_value_items(json.get("toptracks").and_then(|s| s.get("track")));
        Ok(items.into_iter().filter_map(parse_track_value).collect())
    }

    /// Fetches top tracks for a logged-in Last.fm `user` via `user.getTopTracks`.
    pub fn get_user_top_tracks(&self, user: &str, limit: usize) -> MoosyncResult<Vec<Song>> {
        let limit_str = limit.to_string();
        let json = self.get_public_json(
            "user.getTopTracks",
            &[("user", user), ("period", "3month"), ("limit", &limit_str)],
        )?;
        let items = extract_value_items(json.get("toptracks").and_then(|s| s.get("track")));
        Ok(items.into_iter().filter_map(parse_track_value).collect())
    }

    /// Computes the uppercase MD5 `api_sig` required by signed Last.fm API methods.
    fn get_sig(&self, params: &BTreeMap<String, String>) -> String {
        let mut sig_raw = String::new();
        for (key, value) in params {
            if key != "format" && key != "callback" && key != "cb" {
                sig_raw.push_str(key);
                sig_raw.push_str(value);
            }
        }
        sig_raw.push_str(&self.secret);

        let mut hasher = Md5::new();
        hasher.update(sig_raw.as_bytes());
        format!("{:X}", hasher.finalize())
    }

    pub fn login(&self) -> String {
        format!(
            "http://www.last.fm/api/auth/?api_key={}&cb=https://moosync.app/lastfm",
            self.api_key
        )
    }

    pub fn logout(&mut self) {
        self.session = None;
    }

    pub fn authorize(&mut self, code: String) -> MoosyncResult<Session> {
        let token = extract_token(&code).ok_or("Invalid token")?;
        info!("Authorizing Last.fm session with callback token");

        let resp = self
            .get_method::<GetSessionResponse>(ApiMethod::GetSession(token))
            .map_err(|e| format!("Error while authorizing: {e}"))?;
        self.session = Some(resp.session.clone());
        Ok(resp.session)
    }

    pub fn get_username(&self) -> Option<String> {
        self.session.as_ref().map(|session| session.name.clone())
    }

    pub fn set_session(&mut self, session: Session) {
        self.session = Some(session);
    }

    fn get_scrobble_data(&self, song: Song) -> MoosyncResult<ScrobbleData> {
        let Some(session) = &self.session else {
            return Err("User not logged in".into());
        };

        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.clone())
            .unwrap_or_else(|| "unknown".to_string());
        let (track, duration) = match song.song {
            Some(inner) => (
                inner.title.unwrap_or_else(|| "unknown".to_string()),
                inner
                    .duration
                    .map(|d| d.seconds as f64 + (d.nanos as f64 / 1e9)),
            ),
            None => ("unknown".to_string(), None),
        };
        let (album, album_artist) = match song.album {
            Some(album) => (album.album_name, album.album_artist),
            None => (None, None),
        };
        let timestamp = api::unix_timestamp().unwrap_or(0).saturating_sub(20);

        Ok(ScrobbleData {
            artist,
            track,
            timestamp,
            sk: session.key.clone(),
            album,
            duration,
            album_artist,
            ..Default::default()
        })
    }

    pub fn scrobble(&self, song: Song) {
        if let Ok(scrobble_data) = self.get_scrobble_data(song)
            && let Err(e) = self.get_method::<Value>(ApiMethod::Scrobble(scrobble_data))
        {
            error!("Failed to scrobble track {}", e);
        }
    }

    pub fn set_now_playing(&self, song: Song) {
        if let Ok(scrobble_data) = self.get_scrobble_data(song)
            && let Err(e) = self.get_method::<Value>(ApiMethod::UpdateNowPlaying(scrobble_data))
        {
            error!("Failed to update now playing track {}", e);
        }
    }
}
