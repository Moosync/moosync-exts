use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use url::Url;

pub const PACKAGE_PREFIX: &str = "app.moosync.soundcloud:";
pub const API_BASE: &str = "https://api-v2.soundcloud.com";
pub const SOUNDCLOUD_HOME: &str = "https://soundcloud.com";
pub const SOUNDCLOUD_ORIGIN: &str = "https://soundcloud.com";
pub const SOUNDCLOUD_LOGIN_URL: &str = "https://soundcloud.com/signin";
pub const SOUNDCLOUD_REFRESH_URL: &str = "https://secure.soundcloud.com/oauth/token";
pub const WIDEVINE_LICENSE_URL: &str =
    "https://license.media-streaming.soundcloud.cloud/playback/widevine";
pub const SC_APPLICATION_ID: &str = "46941";
pub const LIKES_PLAYLIST_ID: &str = "likes";

static ASSET_URL_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"src="(https://a-v2\.sndcdn\.com/assets/[^"]+\.js)""#).unwrap());

static CLIENT_ID_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"client_id\s*[:=]\s*"([a-zA-Z0-9]{32})""#).unwrap());

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScUser {
    pub id: i64,
    pub username: String,
    pub full_name: String,
    pub first_name: String,
    pub last_name: String,
    pub avatar_url: Option<String>,
    pub track_count: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScTranscodingFormat {
    pub protocol: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScTranscoding {
    pub url: String,
    pub preset: String,
    pub quality: String,
    pub snipped: bool,
    pub format: ScTranscodingFormat,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScMedia {
    pub transcodings: Vec<ScTranscoding>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScTrack {
    pub id: i64,
    pub title: String,
    pub duration: u64,
    pub full_duration: u64,
    pub policy: String,
    pub display_date: Option<String>,
    pub permalink_url: Option<String>,
    pub artwork_url: Option<String>,
    pub genre: Option<String>,
    pub track_authorization: Option<String>,
    pub media: ScMedia,
    pub user: Option<ScUser>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScPlaylistTrackStub {
    pub id: i64,
    pub title: Option<String>,
    pub duration: Option<u64>,
    pub full_duration: Option<u64>,
    pub policy: Option<String>,
    pub display_date: Option<String>,
    pub permalink_url: Option<String>,
    pub artwork_url: Option<String>,
    pub genre: Option<String>,
    pub track_authorization: Option<String>,
    pub media: Option<ScMedia>,
    pub user: Option<ScUser>,
}

impl ScPlaylistTrackStub {
    pub fn into_full_track(self) -> Option<ScTrack> {
        let title = self.title?;
        let media = self.media?;
        Some(ScTrack {
            id: self.id,
            title,
            duration: self.duration.unwrap_or(0),
            full_duration: self.full_duration.unwrap_or(0),
            policy: self.policy.unwrap_or_default(),
            display_date: self.display_date,
            permalink_url: self.permalink_url,
            artwork_url: self.artwork_url,
            genre: self.genre,
            track_authorization: self.track_authorization,
            media,
            user: self.user,
        })
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScPlaylist {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
    pub artwork_url: Option<String>,
    pub track_count: u64,
    pub is_album: bool,
    pub set_type: Option<String>,
    pub display_date: Option<String>,
    pub published_at: Option<String>,
    pub user: Option<ScUser>,
    pub tracks: Vec<ScPlaylistTrackStub>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScPaginatedResponse<T> {
    #[serde(default)]
    pub collection: Vec<T>,
    #[serde(default)]
    pub next_href: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScMediaUrlResponse {
    pub url: String,
    #[serde(rename = "licenseAuthToken")]
    pub license_auth_token: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScLibraryItem {
    #[serde(rename = "type")]
    pub kind_type: String,
    pub playlist: Option<ScPlaylist>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScTrackLike {
    pub track: Option<ScTrack>,
}

/// Single entry returned by SoundCloud's `/charts` endpoint.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScChartItem {
    pub track: Option<ScTrack>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScTokenRefreshResponse {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
}

pub fn parse_sc_id(raw: &str) -> Result<i64, String> {
    let trimmed = raw
        .trim()
        .strip_prefix(PACKAGE_PREFIX)
        .unwrap_or(raw.trim());
    trimmed
        .parse::<i64>()
        .map_err(|err| format!("Invalid SoundCloud ID '{raw}': {err}"))
}

pub fn resolve_artist_name(user: &ScUser) -> Option<String> {
    let username = user.username.trim();
    if !username.is_empty() {
        return Some(username.to_string());
    }
    let full_name = user.full_name.trim();
    if !full_name.is_empty() {
        return Some(full_name.to_string());
    }
    let combined = format!("{} {}", user.first_name.trim(), user.last_name.trim());
    let trimmed = combined.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_string());
    }
    None
}

pub fn upgrade_artwork_url(url: &str) -> String {
    url.replace("-large.", "-t500x500.")
}

pub fn is_blocked_track(track: &ScTrack) -> bool {
    track.policy.eq_ignore_ascii_case("BLOCK")
}

pub fn is_ctr_drm_transcoding(transcoding: &ScTranscoding) -> bool {
    transcoding
        .format
        .protocol
        .eq_ignore_ascii_case("ctr-encrypted-hls")
}

pub fn is_unencrypted_transcoding(transcoding: &ScTranscoding) -> bool {
    let protocol = transcoding.format.protocol.to_ascii_lowercase();
    !protocol.contains("encrypted") && (protocol == "progressive" || protocol == "hls")
}

fn is_candidate_transcoding(transcoding: &ScTranscoding) -> bool {
    is_unencrypted_transcoding(transcoding) || is_ctr_drm_transcoding(transcoding)
}

fn is_hq_transcoding(transcoding: &ScTranscoding) -> bool {
    let quality = transcoding.quality.to_ascii_lowercase();
    let preset = transcoding.preset.to_ascii_lowercase();
    quality == "hq" || preset == "aac_256k"
}

fn is_abr_transcoding(transcoding: &ScTranscoding) -> bool {
    transcoding
        .format
        .mime_type
        .eq_ignore_ascii_case("audio/mpegurl")
}

pub fn is_snipped_track(track: &ScTrack) -> bool {
    if track.policy.eq_ignore_ascii_case("SNIP") {
        return true;
    }
    let mut saw_candidate = false;
    let mut all_snipped = true;
    for transcoding in &track.media.transcodings {
        if is_candidate_transcoding(transcoding) {
            saw_candidate = true;
            if !transcoding.snipped {
                all_snipped = false;
                break;
            }
        }
    }
    saw_candidate && all_snipped
}

fn transcoding_rank(transcoding: &ScTranscoding) -> u8 {
    let protocol = transcoding.format.protocol.to_ascii_lowercase();
    let mime_type = transcoding.format.mime_type.to_ascii_lowercase();
    let preset = transcoding.preset.to_ascii_lowercase();
    let is_abr = is_abr_transcoding(transcoding);
    let is_hq = is_hq_transcoding(transcoding);

    if is_unencrypted_transcoding(transcoding) {
        if is_abr {
            return 10;
        }
        if is_hq {
            return 0;
        }
        if protocol == "progressive" {
            return 2;
        }
        if preset == "aac_160k" {
            return 3;
        }
        if mime_type.starts_with("audio/mpeg") {
            return 4;
        }
        if preset == "aac_96k" {
            return 5;
        }
        return 6;
    }

    if is_abr {
        return 11;
    }
    if is_hq {
        return 1;
    }
    if preset == "aac_160k" {
        return 7;
    }
    if preset == "aac_96k" {
        return 8;
    }
    9
}

pub fn ranked_playable_transcodings(track: &ScTrack) -> Vec<&ScTranscoding> {
    let mut candidates: Vec<&ScTranscoding> = track
        .media
        .transcodings
        .iter()
        .filter(|t| is_candidate_transcoding(t) && !t.snipped)
        .collect();
    candidates.sort_by_key(|t| transcoding_rank(t));
    candidates
}

pub fn select_playable_transcoding(track: &ScTrack) -> Option<&ScTranscoding> {
    ranked_playable_transcodings(track).into_iter().next()
}

pub fn select_unencrypted_transcoding(track: &ScTrack) -> Option<&ScTranscoding> {
    ranked_playable_transcodings(track)
        .into_iter()
        .find(|t| is_unencrypted_transcoding(t))
}

pub fn is_playable_in_search(track: &ScTrack) -> bool {
    !is_blocked_track(track)
        && !is_snipped_track(track)
        && select_playable_transcoding(track).is_some()
}

pub fn effective_duration_ms(track: &ScTrack, prefer_full: bool) -> u64 {
    if prefer_full && track.full_duration > 0 {
        return track.full_duration;
    }
    if track.duration > 0 {
        return track.duration;
    }
    track.full_duration
}

pub fn extract_asset_urls(html: &str) -> Vec<String> {
    ASSET_URL_REGEX
        .captures_iter(html)
        .filter_map(|caps| caps.get(1).map(|m| m.as_str().to_string()))
        .collect()
}

pub fn extract_client_id(js: &str) -> Option<String> {
    CLIENT_ID_REGEX
        .captures(js)
        .and_then(|caps| caps.get(1).map(|m| m.as_str().to_string()))
}

pub fn append_query_params(base_url: &str, params: &[(&str, &str)]) -> Result<String, String> {
    let mut url = Url::parse(base_url).map_err(|err| format!("Invalid URL '{base_url}': {err}"))?;
    {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in params {
            pairs.append_pair(key, value);
        }
    }
    Ok(url.into())
}
