//! Context menu actions for TIDAL Favorite toggle and playlist cache refresh.

use futures::executor::block_on;
use moosync_edk::{
    MoosyncResult,
    api::{ContextMenu, Provider, set_cache_with_ttl},
    types::{
        ContextMenuActionRequest, ContextMenuActionResponse, ContextMenuReturnType,
        RequestedPlaylistContextMenuRequest, RequestedPlaylistContextMenuResponse,
        RequestedPlaylistSongsRequest, RequestedSongContextMenuRequest,
        RequestedSongContextMenuResponse,
    },
};

use crate::TidalExtension;
use crate::cache_keys::{self, LIST_CACHE_TTL_SECS};
use crate::mapper::VIRTUAL_FAVORITE_TRACKS_ID;
use crate::matching::{PACKAGE_NAME, PACKAGE_PREFIX, parse_playlist_id, parse_track_id, strip_package_prefix};

const ACTION_FAV_ADD_PREFIX: &str = "fav_add:";
const ACTION_FAV_REMOVE_PREFIX: &str = "fav_remove:";
const ACTION_REFRESH_PLAYLIST_PREFIX: &str = "refresh_playlist:";

impl ContextMenu for TidalExtension {
    fn requested_song_context_menu(
        &self,
        req: RequestedSongContextMenuRequest,
    ) -> MoosyncResult<RequestedSongContextMenuResponse> {
        let Some(song) = req.songs.first() else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        let Some(inner) = song.song.as_ref() else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        let Some(raw_id) = inner.id.as_deref() else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        if inner.extension.as_deref() != Some(PACKAGE_NAME) && !raw_id.starts_with(PACKAGE_PREFIX) {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }
        let Some(track_id) = parse_track_id(raw_id) else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        if self.session.lock().unwrap().is_none() {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }

        let is_fav = self.favorite_ids.lock().unwrap().contains(&track_id);
        let (name, prefix) = if is_fav {
            ("Remove from TIDAL Favorites", ACTION_FAV_REMOVE_PREFIX)
        } else {
            ("Add to TIDAL Favorites", ACTION_FAV_ADD_PREFIX)
        };
        Ok(RequestedSongContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: name.into(),
                icon: String::new(),
                action_id: format!("{prefix}{track_id}"),
            }),
        })
    }

    fn requested_playlist_context_menu(
        &self,
        req: RequestedPlaylistContextMenuRequest,
    ) -> MoosyncResult<RequestedPlaylistContextMenuResponse> {
        let Some(playlist) = req.playlist else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };
        let raw_id = playlist.playlist_id.as_deref().unwrap_or("");
        let clean_id = strip_package_prefix(raw_id);
        let is_tidal = clean_id == VIRTUAL_FAVORITE_TRACKS_ID
            || playlist.extension.as_deref() == Some(PACKAGE_NAME)
            || raw_id.starts_with(PACKAGE_PREFIX);
        if !is_tidal || parse_playlist_id(clean_id).is_none() || self.session.lock().unwrap().is_none() {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        }
        Ok(RequestedPlaylistContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: "Refresh TIDAL Playlist".into(),
                icon: String::new(),
                action_id: format!("{ACTION_REFRESH_PLAYLIST_PREFIX}{clean_id}"),
            }),
        })
    }

    fn context_menu_action(
        &self,
        req: ContextMenuActionRequest,
    ) -> MoosyncResult<ContextMenuActionResponse> {
        let action = strip_package_prefix(&req.action_id);
        if let Some(id_str) = action.strip_prefix(ACTION_FAV_ADD_PREFIX) {
            let track_id = id_str
                .parse::<u64>()
                .map_err(|e| format!("Invalid track id: {e}"))?;
            {
                let client = self.client.lock().unwrap();
                block_on(client.add_favorite_track(track_id))
                    .map_err(|e| format!("Failed to add TIDAL favorite: {e}"))?;
            }
            self.favorite_ids.lock().unwrap().insert(track_id);
            return Ok(ContextMenuActionResponse {});
        }
        if let Some(id_str) = action.strip_prefix(ACTION_FAV_REMOVE_PREFIX) {
            let track_id = id_str
                .parse::<u64>()
                .map_err(|e| format!("Invalid track id: {e}"))?;
            {
                let client = self.client.lock().unwrap();
                block_on(client.remove_favorite_track(track_id))
                    .map_err(|e| format!("Failed to remove TIDAL favorite: {e}"))?;
            }
            self.favorite_ids.lock().unwrap().remove(&track_id);
            return Ok(ContextMenuActionResponse {});
        }
        if let Some(playlist_id) = action.strip_prefix(ACTION_REFRESH_PLAYLIST_PREFIX) {
            let resp = self.requested_playlist_songs(RequestedPlaylistSongsRequest {
                id: playlist_id.to_string(),
                refresh: true,
                page_token: None,
            })?;
            let key = cache_keys::playlist_songs(playlist_id, None);
            let _ = set_cache_with_ttl(&key, &resp, Some(LIST_CACHE_TTL_SECS));
            return Ok(ContextMenuActionResponse {});
        }
        Err(format!("Unknown TIDAL context menu action: {action}").into())
    }
}
