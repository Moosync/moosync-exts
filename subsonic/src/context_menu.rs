use moosync_edk::{
    MoosyncResult,
    api::{ContextMenu, set_cache_with_ttl},
    types::{
        ContextMenuActionRequest, ContextMenuActionResponse, ContextMenuReturnType,
        RequestedPlaylistContextMenuRequest, RequestedPlaylistContextMenuResponse,
        RequestedPlaylistSongsResponse, RequestedSongContextMenuRequest,
        RequestedSongContextMenuResponse,
    },
};

use crate::SubsonicExtension;
use crate::cache_keys;
use crate::mapper::{is_subsonic_song, song_raw_id};
use crate::matching::{PACKAGE_NAME, VIRTUAL_PREFIX, strip_package_prefix};

const ACTION_STAR_PREFIX: &str = "star:";
const ACTION_UNSTAR_PREFIX: &str = "unstar:";
const ACTION_REFRESH_PLAYLIST_PREFIX: &str = "refresh_playlist:";
const PLAYLIST_CACHE_TTL_SECS: u64 = 1800;

impl ContextMenu for SubsonicExtension {
    fn requested_song_context_menu(
        &self,
        req: RequestedSongContextMenuRequest,
    ) -> MoosyncResult<RequestedSongContextMenuResponse> {
        let Some(song) = req.songs.first() else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };
        if !is_subsonic_song(song) {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }
        let Some(raw_id) = song_raw_id(song) else {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        };

        let mut session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Ok(RequestedSongContextMenuResponse { menu: None });
        }

        let is_starred = session.is_song_starred(&raw_id);
        let menu = if is_starred {
            ContextMenuReturnType {
                name: "Unstar on Subsonic".into(),
                icon: String::new(),
                action_id: format!("{ACTION_UNSTAR_PREFIX}{raw_id}"),
            }
        } else {
            ContextMenuReturnType {
                name: "Star on Subsonic".into(),
                icon: String::new(),
                action_id: format!("{ACTION_STAR_PREFIX}{raw_id}"),
            }
        };

        Ok(RequestedSongContextMenuResponse { menu: Some(menu) })
    }

    fn requested_playlist_context_menu(
        &self,
        req: RequestedPlaylistContextMenuRequest,
    ) -> MoosyncResult<RequestedPlaylistContextMenuResponse> {
        let Some(playlist) = req.playlist else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };
        let is_subsonic = playlist.extension.as_deref() == Some(PACKAGE_NAME)
            || playlist
                .playlist_id
                .as_deref()
                .is_some_and(|id| id.starts_with("app.moosync.subsonic:"));
        if !is_subsonic {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        }
        let Some(raw_id) = playlist
            .playlist_id
            .as_deref()
            .map(strip_package_prefix)
            .filter(|id| !id.is_empty() && !id.starts_with(VIRTUAL_PREFIX))
        else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };

        let session = self.session.lock().unwrap();
        if !session.is_connected() {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        }

        Ok(RequestedPlaylistContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: "Refresh Subsonic Playlist".into(),
                icon: String::new(),
                action_id: format!("{ACTION_REFRESH_PLAYLIST_PREFIX}{raw_id}"),
            }),
        })
    }

    fn context_menu_action(
        &self,
        req: ContextMenuActionRequest,
    ) -> MoosyncResult<ContextMenuActionResponse> {
        let raw_action_id = req.action_id.as_str();
        let action_id = raw_action_id
            .strip_prefix("extension:app.moosync.subsonic:")
            .or_else(|| raw_action_id.strip_prefix("app.moosync.subsonic:"))
            .unwrap_or(raw_action_id);
        if let Some(song_id) = action_id.strip_prefix(ACTION_STAR_PREFIX) {
            let mut session = self.session.lock().unwrap();
            session
                .star_song(song_id)
                .map_err(moosync_edk::MoosyncError::String)?;
            return Ok(ContextMenuActionResponse {});
        }
        if let Some(song_id) = action_id.strip_prefix(ACTION_UNSTAR_PREFIX) {
            let mut session = self.session.lock().unwrap();
            session
                .unstar_song(song_id)
                .map_err(moosync_edk::MoosyncError::String)?;
            return Ok(ContextMenuActionResponse {});
        }
        if let Some(playlist_id) = action_id.strip_prefix(ACTION_REFRESH_PLAYLIST_PREFIX) {
            let session = self.session.lock().unwrap();
            let songs = session
                .fetch_playlist_songs(playlist_id)
                .map_err(moosync_edk::MoosyncError::String)?;
            let cache_key = cache_keys::playlist_songs(&session.cache_namespace(), playlist_id, None);
            let resp = RequestedPlaylistSongsResponse {
                songs,
                next_page_token: None,
            };
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(PLAYLIST_CACHE_TTL_SECS));
            return Ok(ContextMenuActionResponse {});
        }
        Err(format!("Unknown Subsonic context menu action: {action_id}").into())
    }
}
