//! Context menu actions for Bandcamp wishlist toggling and playlist refresh.

use moosync_edk::{
    MoosyncResult,
    api::{ContextMenu, set_cache_with_ttl},
    types::{
        ContextMenuActionRequest, ContextMenuActionResponse, ContextMenuReturnType,
        RequestedPlaylistContextMenuRequest, RequestedPlaylistContextMenuResponse,
        RequestedPlaylistSongsRequest, RequestedSongContextMenuRequest,
        RequestedSongContextMenuResponse,
    },
};

use crate::BandcampExtension;
use crate::cache_keys::{self, LIST_CACHE_TTL_SECS};
use crate::fan_api::set_wishlist_item;
use crate::mapper::{VIRTUAL_COLLECTION_ID, VIRTUAL_FOLLOWING_ID, VIRTUAL_WISHLIST_ID};
use crate::matching::{PACKAGE_NAME, parse_track_id, strip_package_prefix};
use moosync_edk::api::Provider;

const ACTION_WISHLIST_ADD_PREFIX: &str = "wishlist_add:";
const ACTION_WISHLIST_REMOVE_PREFIX: &str = "wishlist_remove:";
const ACTION_REFRESH_PLAYLIST_PREFIX: &str = "refresh_playlist:";

impl ContextMenu for BandcampExtension {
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
        if inner.extension.as_deref() != Some(PACKAGE_NAME)
            && !raw_id.starts_with(crate::matching::PACKAGE_PREFIX)
        {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }
        let Some(track_ref) = parse_track_id(raw_id) else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        if self.identity.lock().unwrap().is_none() {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }

        let in_wishlist = self
            .wishlist_ids
            .lock()
            .unwrap()
            .contains(&track_ref.tralbum_id);
        let (name, prefix) = if in_wishlist {
            ("Remove from Bandcamp Wishlist", ACTION_WISHLIST_REMOVE_PREFIX)
        } else {
            ("Add to Bandcamp Wishlist", ACTION_WISHLIST_ADD_PREFIX)
        };
        Ok(RequestedSongContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: name.into(),
                icon: String::new(),
                action_id: format!(
                    "{prefix}{}:{}",
                    track_ref.tralbum_type, track_ref.tralbum_id
                ),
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
        let is_bc_playlist = matches!(
            clean_id,
            VIRTUAL_COLLECTION_ID | VIRTUAL_WISHLIST_ID | VIRTUAL_FOLLOWING_ID
        );
        if !is_bc_playlist || self.identity.lock().unwrap().is_none() {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        }
        Ok(RequestedPlaylistContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: "Refresh Bandcamp Playlist".into(),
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
        if let Some(rest) = action.strip_prefix(ACTION_WISHLIST_ADD_PREFIX) {
            return self.toggle_wishlist(rest, true);
        }
        if let Some(rest) = action.strip_prefix(ACTION_WISHLIST_REMOVE_PREFIX) {
            return self.toggle_wishlist(rest, false);
        }
        if let Some(playlist_id) = action.strip_prefix(ACTION_REFRESH_PLAYLIST_PREFIX) {
            let resp = self.requested_playlist_songs(RequestedPlaylistSongsRequest {
                id: playlist_id.to_string(),
                refresh: true,
                page_token: None,
            })?;
            if let Some(fan) = self.identity.lock().unwrap().clone() {
                let key = cache_keys::playlist_songs(fan.fan_id, playlist_id, None);
                let _ = set_cache_with_ttl(&key, &resp, Some(LIST_CACHE_TTL_SECS));
            }
            return Ok(ContextMenuActionResponse {});
        }
        Err(format!("Unknown Bandcamp context menu action: {action}").into())
    }
}

impl BandcampExtension {
    fn toggle_wishlist(&self, encoded: &str, add: bool) -> MoosyncResult<ContextMenuActionResponse> {
        let (item_type_raw, item_id_raw) = encoded
            .split_once(':')
            .ok_or("Malformed wishlist action id")?;
        let item_id = item_id_raw
            .parse::<u64>()
            .map_err(|e| format!("Invalid item id: {e}"))?;
        let item_type = if item_type_raw == "t" { "track" } else { "album" };
        let cookie = self
            .cookie
            .lock()
            .unwrap()
            .clone()
            .ok_or("Not logged in to Bandcamp")?;
        let fan = self
            .identity
            .lock()
            .unwrap()
            .clone()
            .ok_or("Not logged in to Bandcamp")?;
        set_wishlist_item(&self.client, &cookie, &fan.url, fan.fan_id, item_id, item_type, add)?;
        let mut wishlist = self.wishlist_ids.lock().unwrap();
        if add {
            wishlist.insert(item_id);
        } else {
            wishlist.remove(&item_id);
        }
        Ok(ContextMenuActionResponse {})
    }
}
