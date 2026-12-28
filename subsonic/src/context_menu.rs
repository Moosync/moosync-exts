//! Context menu actions for starring/unstarring Subsonic songs and refreshing playlists.

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{ContextMenu, set_cache_with_ttl},
    types::{
        ContextMenuActionRequest, ContextMenuActionResponse, ContextMenuReturnType,
        RequestedPlaylistContextMenuRequest, RequestedPlaylistContextMenuResponse,
        RequestedPlaylistSongsResponse, RequestedSongContextMenuRequest,
        RequestedSongContextMenuResponse,
    },
};

use crate::SubsonicExtension;
use crate::cache_keys::{self, PLAYLIST_CACHE_TTL_SECS};
use crate::mapper::{is_subsonic_song, song_raw_id};
use crate::matching::{
    VIRTUAL_PREFIX, extract_subsonic_entity_id, paginate_slice, strip_package_prefix,
};
use crate::provider::SONG_PAGE_SIZE;

const ACTION_STAR_PREFIX: &str = "star:";
const ACTION_UNSTAR_PREFIX: &str = "unstar:";
const ACTION_REFRESH_PLAYLIST_PREFIX: &str = "refresh_playlist:";

impl ContextMenu for SubsonicExtension {
    /// Returns a Star or Unstar context menu entry for the first selected Subsonic song.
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

        let (name, prefix) = if session.is_song_starred(&raw_id) {
            ("Unstar on Subsonic", ACTION_UNSTAR_PREFIX)
        } else {
            ("Star on Subsonic", ACTION_STAR_PREFIX)
        };
        Ok(RequestedSongContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: name.into(),
                icon: String::new(),
                action_id: format!("{prefix}{raw_id}"),
            }),
        })
    }

    /// Returns a Refresh entry for non-virtual Subsonic playlists.
    fn requested_playlist_context_menu(
        &self,
        req: RequestedPlaylistContextMenuRequest,
    ) -> MoosyncResult<RequestedPlaylistContextMenuResponse> {
        let Some(playlist) = req.playlist else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };
        let Some(raw_id) = extract_subsonic_entity_id(
            playlist.playlist_id.as_deref(),
            playlist.extension.as_deref(),
        )
        .filter(|id| !id.starts_with(VIRTUAL_PREFIX))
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

    /// Dispatches star, unstar, and playlist refresh actions to the Subsonic server.
    fn context_menu_action(
        &self,
        req: ContextMenuActionRequest,
    ) -> MoosyncResult<ContextMenuActionResponse> {
        let action_id = strip_package_prefix(&req.action_id);
        if let Some(song_id) = action_id.strip_prefix(ACTION_STAR_PREFIX) {
            self.session
                .lock()
                .unwrap()
                .star_song(song_id)
                .map_err(MoosyncError::String)?;
            return Ok(ContextMenuActionResponse {});
        }
        if let Some(song_id) = action_id.strip_prefix(ACTION_UNSTAR_PREFIX) {
            self.session
                .lock()
                .unwrap()
                .unstar_song(song_id)
                .map_err(MoosyncError::String)?;
            return Ok(ContextMenuActionResponse {});
        }
        if let Some(playlist_id) = action_id.strip_prefix(ACTION_REFRESH_PLAYLIST_PREFIX) {
            let mut session = self.session.lock().unwrap();
            let songs = session
                .fetch_playlist_songs(playlist_id)
                .map_err(MoosyncError::String)?;
            session.put_cached_song_list(format!("playlist:{playlist_id}"), songs.clone());
            let (page, next_page_token) = paginate_slice(songs, 0, SONG_PAGE_SIZE);
            let cache_key =
                cache_keys::playlist_songs(&session.cache_namespace(), playlist_id, None);
            let resp = RequestedPlaylistSongsResponse {
                songs: page,
                next_page_token,
            };
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(PLAYLIST_CACHE_TTL_SECS));
            return Ok(ContextMenuActionResponse {});
        }
        Err(format!("Unknown Subsonic context menu action: {action_id}").into())
    }
}
