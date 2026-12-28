use std::sync::{Arc, Mutex};

use moosync_edk::{
    MoosyncResult,
    api::{
        ContextMenu, DatabaseEvents, Extension, PlayerEvents, PlayerProvider, register_oauth,
    },
    error,
    handler::register_extension,
    info,
    types::{
        CanPlayRequest, CanPlayResponse, PlayerLoadTrackRequest, PlayerLoadTrackResponse,
        PlayerPauseRequest, PlayerPauseResponse, PlayerPlayRequest, PlayerPlayResponse,
        PlayerQueueNextTrackRequest, PlayerQueueNextTrackResponse, PlayerSeekRequest,
        PlayerSeekResponse, PlayerSetAudioConfigRequest, PlayerSetAudioConfigResponse,
        PlayerSetVolumeRequest, PlayerSetVolumeResponse, PlayerStopRequest, PlayerStopResponse,
        RegisterOauthRequest,
    },
    warn,
};

mod accounts;
mod cache_keys;
mod config;
mod errors;
mod guidance;
mod official_api;
mod pagination;
mod provider;
mod recommendations;
mod soloist;
mod spotapi;
mod url_parser;

use config::{load_soloist_api_key, register_prefs};
use official_api::ApiClient;
use soloist::SoloistPlayer;
use spotapi::SpotApi;

pub(crate) struct SpotifyExtension {
    pub(crate) api_client: Mutex<Option<ApiClient>>,
    pub(crate) spotapi: SpotApi,
    pub(crate) soloist_player: Arc<SoloistPlayer>,
}

impl SpotifyExtension {
    pub(crate) fn new() -> Self {
        let mut extension = Self {
            api_client: Mutex::new(None),
            spotapi: SpotApi::new(),
            soloist_player: Arc::new(SoloistPlayer::new()),
        };
        extension.create_client_if_possible();
        extension.set_client_tokens();
        extension.init_soloist_port();
        extension.init_soloist_audio_quality();
        extension.sync_account();
        extension.ensure_soloist_pairing();
        extension
    }
}

impl PlayerEvents for SpotifyExtension {}
impl DatabaseEvents for SpotifyExtension {}
impl Extension for SpotifyExtension {}
impl ContextMenu for SpotifyExtension {}

impl PlayerProvider for SpotifyExtension {
    fn can_play(&self, req: CanPlayRequest) -> MoosyncResult<CanPlayResponse> {
        info!("can_play called for src: {}", req.src);
        let is_spotify = req.src.starts_with("app.moosync.spotify:")
            || req.src.starts_with("spotify:track:")
            || req
                .song
                .as_ref()
                .and_then(|s| s.song.as_ref())
                .and_then(|i| i.id.as_deref())
                .is_some_and(|id| id.starts_with("app.moosync.spotify:"));

        if !is_spotify {
            info!("can_play: not a spotify track");
            return Ok(CanPlayResponse { can_play: false });
        }

        if !self.is_premium() {
            warn!("can_play: user is not premium");
            return Ok(CanPlayResponse { can_play: false });
        }

        if self.soloist_player.has_provision_failure() {
            return Ok(CanPlayResponse { can_play: false });
        }

        if self.soloist_player.has_session_lock_conflict() {
            warn!("can_play: soloist blocked by another running session");
            return Ok(CanPlayResponse { can_play: false });
        }

        if self.soloist_player.has_daemon_failure() {
            warn!("can_play: soloist daemon previously failed");
            return Ok(CanPlayResponse { can_play: false });
        }

        if !self.soloist_player.is_paired() {
            if self.soloist_player.has_pairing_failure() {
                warn!("can_play: soloist pairing previously failed");
                return Ok(CanPlayResponse { can_play: false });
            }
            let api_key = load_soloist_api_key();
            if api_key.is_empty() {
                self.soloist_player.mark_daemon_failed();
                return Ok(CanPlayResponse { can_play: false });
            }
            let paired = self.soloist_player.poll_pairing_status().unwrap_or(false);
            if paired {
                if let Err(err) = self.soloist_player.start_soloist(true, &api_key) {
                    error!("start_soloist failed: {}", err);
                    self.update_soloist_status();
                    return Ok(CanPlayResponse { can_play: false });
                }
                self.update_soloist_status();
                return Ok(CanPlayResponse {
                    can_play: self.soloist_player.is_running(),
                });
            }
            if !self.soloist_player.has_pairing_failure()
                && let Err(err) = self.soloist_player.start_pairing_mode(true, &api_key)
            {
                error!("start_pairing_mode failed: {}", err);
            }
            self.update_soloist_status();
            return Ok(CanPlayResponse { can_play: false });
        }

        if !self.soloist_player.is_running_or_pairing_handoff() {
            warn!("can_play: soloist process is not running");
            return Ok(CanPlayResponse { can_play: false });
        }

        Ok(CanPlayResponse { can_play: true })
    }

    fn player_load_track(
        &self,
        req: PlayerLoadTrackRequest,
    ) -> MoosyncResult<PlayerLoadTrackResponse> {
        let is_premium = self.is_premium();
        let api_key = load_soloist_api_key();
        self.soloist_player.start_soloist(is_premium, &api_key)?;
        self.soloist_player
            .load_track(&req.src, req.song.as_ref())?;
        Ok(PlayerLoadTrackResponse {})
    }

    fn player_play(&self, _req: PlayerPlayRequest) -> MoosyncResult<PlayerPlayResponse> {
        self.soloist_player.play()?;
        Ok(PlayerPlayResponse {})
    }

    fn player_pause(&self, _req: PlayerPauseRequest) -> MoosyncResult<PlayerPauseResponse> {
        self.soloist_player.pause()?;
        Ok(PlayerPauseResponse {})
    }

    fn player_stop(&self, _req: PlayerStopRequest) -> MoosyncResult<PlayerStopResponse> {
        self.soloist_player.stop()?;
        Ok(PlayerStopResponse {})
    }

    fn player_seek(&self, req: PlayerSeekRequest) -> MoosyncResult<PlayerSeekResponse> {
        self.soloist_player.seek(req.position)?;
        Ok(PlayerSeekResponse {})
    }

    fn player_set_volume(
        &self,
        req: PlayerSetVolumeRequest,
    ) -> MoosyncResult<PlayerSetVolumeResponse> {
        self.soloist_player.set_volume(req.volume)?;
        Ok(PlayerSetVolumeResponse {})
    }

    fn player_set_audio_config(
        &self,
        req: PlayerSetAudioConfigRequest,
    ) -> MoosyncResult<PlayerSetAudioConfigResponse> {
        self.soloist_player.set_audio_config(req.gapless_enabled);
        Ok(PlayerSetAudioConfigResponse {})
    }

    fn player_queue_next_track(
        &self,
        req: PlayerQueueNextTrackRequest,
    ) -> MoosyncResult<PlayerQueueNextTrackResponse> {
        let queued = self
            .soloist_player
            .queue_next_track(&req.src, req.song.as_ref())?;
        Ok(PlayerQueueNextTrackResponse { queued })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing spotify extension");

    let extension = SpotifyExtension::new();
    let status_item = extension.soloist_player.status_preference_item();

    register_extension(Box::new(extension)).unwrap();
    register_prefs(status_item).unwrap();
    let _ = register_oauth(RegisterOauthRequest {
        url: "spotifyoauthcallback".into(),
    });

    info!("Initialized spotify extension");
}

fn main() {}
