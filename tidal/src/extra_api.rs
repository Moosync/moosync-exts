//! Additional TIDAL v1 endpoints not yet exposed on `tidalrs::TidalClient`.

use moosync_edk::{
    MoosyncResult,
    http::{HttpRequest, request},
};
use serde::{Deserialize, de::DeserializeOwned};
use tidalrs::{List, Playlist, Track};

pub const API_BASE: &str = "https://api.tidal.com/v1";

#[derive(Debug, Deserialize)]
struct FavoritePlaylistWrapper {
    playlist: Playlist,
}

pub fn tidal_get_json<T: DeserializeOwned>(
    url: &str,
    access_token: &str,
    label: &str,
) -> MoosyncResult<Option<T>> {
    let req = HttpRequest::get(url).header("authorization", format!("Bearer {access_token}"));
    let resp = request(&req).map_err(|e| format!("TIDAL {label} failed: {e}"))?;
    if !resp.is_success() {
        return Ok(None);
    }
    let parsed = resp
        .json::<T>()
        .map_err(|e| format!("Invalid TIDAL {label} JSON: {e}"))?;
    Ok(Some(parsed))
}

pub fn fetch_artist_top_tracks(
    access_token: &str,
    country_code: &str,
    artist_id: u64,
    offset: u32,
    limit: u32,
) -> MoosyncResult<List<Track>> {
    let url = format!(
        "{API_BASE}/artists/{artist_id}/toptracks?countryCode={country_code}&offset={offset}&limit={limit}"
    );
    tidal_get_json(&url, access_token, "artist toptracks")?
        .ok_or_else(|| "TIDAL artist toptracks returned non-success HTTP status".into())
}

pub fn fetch_favorite_playlists(
    access_token: &str,
    country_code: &str,
    user_id: u64,
    limit: u32,
) -> MoosyncResult<Vec<Playlist>> {
    let url = format!(
        "{API_BASE}/users/{user_id}/favorites/playlists?countryCode={country_code}&offset=0&limit={limit}"
    );
    let page: List<FavoritePlaylistWrapper> =
        tidal_get_json(&url, access_token, "favorite playlists")?
            .ok_or_else(|| "TIDAL favorite playlists returned non-success HTTP status")?;
    Ok(page.items.into_iter().map(|w| w.playlist).collect())
}
