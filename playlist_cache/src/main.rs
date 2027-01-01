//! WASM entry point of the Playlist Cache extension.
//!
//! Exposes a "Download Playlist" item in the playlist context menu and feeds
//! playlist songs (page by page for remote playlists) directly into Moosync's
//! shared background preload queue via `preload_songs`.

#![no_main]

use moosync_edk::{
    api::{
        Accounts, ContextMenu, DatabaseEvents, Extension, MoosyncResult, PlayerEvents,
        PlayerProvider, PreferenceEvents, Provider, get_provider_playlist_content, get_song,
        preload_songs, register_extension,
    },
    info,
    types::{
        ContextMenuActionRequest, ContextMenuActionResponse, ContextMenuReturnType,
        GetProviderPlaylistContentRequest, GetSongOptions, GetSongRequest, Playlist,
        PreloadSongsRequest, RequestedPlaylistContextMenuRequest,
        RequestedPlaylistContextMenuResponse,
    },
    warn,
};
use playlist_cache_core::{
    MENU_TITLE, Page, build_action_id, parse_action_id, preload_playlist,
};

struct PlaylistCache;

impl Extension for PlaylistCache {}
impl Accounts for PlaylistCache {}
impl Provider for PlaylistCache {}
impl DatabaseEvents for PlaylistCache {}
impl PlayerEvents for PlaylistCache {}
impl PlayerProvider for PlaylistCache {}
impl PreferenceEvents for PlaylistCache {}

impl ContextMenu for PlaylistCache {
    fn requested_playlist_context_menu(
        &self,
        req: RequestedPlaylistContextMenuRequest,
    ) -> MoosyncResult<RequestedPlaylistContextMenuResponse> {
        let Some(playlist) = req.playlist else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };
        if playlist.smart_playlist_config.is_some() {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        }
        let Some(playlist_id) = playlist.playlist_id.as_deref() else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };
        let Some(action_id) = build_action_id(playlist_id, playlist.extension.as_deref()) else {
            return Ok(RequestedPlaylistContextMenuResponse { menu: None });
        };
        Ok(RequestedPlaylistContextMenuResponse {
            menu: Some(ContextMenuReturnType {
                name: MENU_TITLE.to_string(),
                icon: String::new(),
                action_id,
            }),
        })
    }

    fn context_menu_action(
        &self,
        req: ContextMenuActionRequest,
    ) -> MoosyncResult<ContextMenuActionResponse> {
        let Some(target) = parse_action_id(&req.action_id) else {
            return Err(format!("Unknown playlist cache action '{}'", req.action_id).into());
        };

        let scheduled = preload_playlist(
            &target,
            |playlist_id| {
                let response = get_song(GetSongRequest {
                    options: Some(GetSongOptions {
                        playlist: Some(Playlist {
                            playlist_id: Some(playlist_id.to_string()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                })?;
                Ok(response.songs)
            },
            |provider, playlist_id, page_token| {
                let response =
                    get_provider_playlist_content(GetProviderPlaylistContentRequest {
                        provider: provider.to_string(),
                        playlist_id: playlist_id.to_string(),
                        refresh: false,
                        page_token: page_token.map(str::to_string),
                    })?;
                Ok(Page {
                    songs: response.songs,
                    next_page_token: response.next_page_token,
                })
            },
            |songs| {
                preload_songs(PreloadSongsRequest { songs })?;
                Ok(())
            },
        )?;

        info!("Scheduled {} playlist song(s) for preload", scheduled);
        Ok(ContextMenuActionResponse {})
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    if let Err(error) = register_extension(Box::new(PlaylistCache)) {
        warn!("Failed to register Playlist Cache: {:?}", error);
    }
}
