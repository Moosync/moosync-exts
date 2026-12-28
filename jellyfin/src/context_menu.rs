//! Context menu actions for Jellyfin/Emby favorites and playlist cache invalidation.

use moosync_edk::{
    MoosyncResult,
    api::{ContextMenu, set_cache},
    types::{
        ContextMenuActionRequest, ContextMenuActionResponse, ContextMenuReturnType,
        RequestedPlaylistContextMenuRequest, RequestedPlaylistContextMenuResponse,
        RequestedSongContextMenuRequest, RequestedSongContextMenuResponse,
    },
};

use crate::{JellyfinExtension, playlist_epoch};
use crate::mapper::{is_jellyfin_id, strip_item_id};

impl ContextMenu for JellyfinExtension {
    fn requested_song_context_menu(
        &self,
        req: RequestedSongContextMenuRequest,
    ) -> MoosyncResult<RequestedSongContextMenuResponse> {
        let Some(song) = req.songs.first().and_then(|s| s.song.as_ref()) else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        let raw_id = song.id.as_deref().unwrap_or("");
        if !is_jellyfin_id(raw_id)
            && !song
                .extension
                .as_deref()
                .is_some_and(|e| e.contains("jellyfin"))
        {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }
        let item_id = strip_item_id(raw_id);
        let is_fav = {
            let client = self.client.lock().unwrap();
            if client.session.is_none() || item_id.is_empty() {
                None
            } else {
                Some(
                    client
                        .get_item(&item_id)
                        .ok()
                        .and_then(|i| i.user_data.flatten())
                        .and_then(|u| u.is_favorite)
                        .unwrap_or(false),
                )
            }
        };
        let Some(fav) = is_fav else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        let (name, prefix) = if fav {
            ("Unfavorite on Jellyfin", "unfav:")
        } else {
            ("Favorite on Jellyfin", "fav:")
        };
        Ok(RequestedSongContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: name.to_string(),
                icon: String::new(),
                action_id: format!("{prefix}{item_id}"),
            }),
        })
    }

    fn requested_playlist_context_menu(
        &self,
        req: RequestedPlaylistContextMenuRequest,
    ) -> MoosyncResult<RequestedPlaylistContextMenuResponse> {
        let Some(pl) = req.playlist else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };
        let raw_id = pl.playlist_id.as_deref().unwrap_or("");
        if !is_jellyfin_id(raw_id)
            && !raw_id.starts_with("virtual:")
            && !pl
                .extension
                .as_deref()
                .is_some_and(|e| e.contains("jellyfin"))
        {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        }
        Ok(RequestedPlaylistContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: "Refresh Playlist".to_string(),
                icon: String::new(),
                action_id: format!("refresh_playlist:{}", strip_item_id(raw_id)),
            }),
        })
    }

    fn context_menu_action(
        &self,
        req: ContextMenuActionRequest,
    ) -> MoosyncResult<ContextMenuActionResponse> {
        let action = req.action_id.trim();
        if let Some(id) = action.strip_prefix("fav:") {
            self.client.lock().unwrap().set_favorite(id, true)?;
        } else if let Some(id) = action.strip_prefix("unfav:") {
            self.client.lock().unwrap().set_favorite(id, false)?;
        } else if let Some(id) = action.strip_prefix("refresh_playlist:")
            && let Ok(scope) = self.cache_scope()
        {
            let next = playlist_epoch(&scope, id) + 1;
            let _ = set_cache(&format!("{scope}:pl_epoch:{id}"), &next);
        }
        Ok(ContextMenuActionResponse {})
    }
}
