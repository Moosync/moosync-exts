//! Additional TIDAL v1 endpoints not yet exposed on `tidalrs::TidalClient`.

use futures::executor::block_on;
use moosync_edk::MoosyncResult;
use reqwest::Client;
use serde::Deserialize;
use tidalrs::{List, Playlist, Track};

const API_BASE: &str = "https://api.tidal.com/v1";

#[derive(Debug, Deserialize)]
struct FavoritePlaylistWrapper {
    playlist: Playlist,
}

pub fn fetch_artist_top_tracks(
    client: &Client,
    access_token: &str,
    country_code: &str,
    artist_id: u64,
    offset: u32,
    limit: u32,
) -> MoosyncResult<List<Track>> {
    let url = format!(
        "{API_BASE}/artists/{artist_id}/toptracks?countryCode={country_code}&offset={offset}&limit={limit}"
    );
    let resp = block_on(client.get(&url).bearer_auth(access_token).send())
        .map_err(|e| format!("TIDAL artist toptracks failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("TIDAL artist toptracks HTTP {}", resp.status()).into());
    }
    block_on(resp.json::<List<Track>>())
        .map_err(|e| format!("Invalid TIDAL artist toptracks JSON: {e}").into())
}

pub fn fetch_favorite_playlists(
    client: &Client,
    access_token: &str,
    country_code: &str,
    user_id: u64,
    limit: u32,
) -> MoosyncResult<Vec<Playlist>> {
    let url = format!(
        "{API_BASE}/users/{user_id}/favorites/playlists?countryCode={country_code}&offset=0&limit={limit}"
    );
    let resp = block_on(client.get(&url).bearer_auth(access_token).send())
        .map_err(|e| format!("TIDAL favorite playlists failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("TIDAL favorite playlists HTTP {}", resp.status()).into());
    }
    let page = block_on(resp.json::<List<FavoritePlaylistWrapper>>())
        .map_err(|e| format!("Invalid TIDAL favorite playlists JSON: {e}"))?;
    Ok(page.items.into_iter().map(|w| w.playlist).collect())
}
