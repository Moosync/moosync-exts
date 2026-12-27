mod binary_paths;
mod downloader;
pub mod elf_align;
mod parser;
mod prefs;
mod process;
mod protocol;
mod provision;
mod runtime;
mod state;
mod ws;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::duration_to_proto,
    types::{Duration as ProtoDuration, LoadingEvent, PreferenceItem, Song, player_event},
    warn,
};

pub use prefs::SoloistAudioQuality;
use protocol::SoloistWsCommand;
use runtime::SoloistRuntime;
pub use runtime::SoloistStatus;
use state::uri_to_song_id;
use ws::{emit_player_event, send_ws_command};

pub struct SoloistPlayer {
    runtime: Arc<SoloistRuntime>,
}

impl SoloistPlayer {
    pub fn new() -> Self {
        Self {
            runtime: Arc::new(SoloistRuntime::new()),
        }
    }

    pub fn set_status(&self, status: SoloistStatus) {
        self.runtime.set_status(status);
    }

    pub fn status_preference_item(&self) -> PreferenceItem {
        self.runtime.status_preference_item()
    }

    pub fn is_paired(&self) -> bool {
        self.runtime.is_paired()
    }

    pub fn has_provision_failure(&self) -> bool {
        matches!(
            *provision::SOLOIST_PROVISION_STATE.lock().unwrap(),
            Some(Err(_))
        )
    }

    pub fn has_daemon_failure(&self) -> bool {
        self.runtime.daemon_failed.load(Ordering::SeqCst)
    }

    pub fn mark_daemon_failed(&self) {
        self.runtime.daemon_failed.store(true, Ordering::SeqCst);
    }

    pub fn has_pairing_failure(&self) -> bool {
        self.runtime.pairing_failed.load(Ordering::SeqCst)
    }

    pub fn is_running(&self) -> bool {
        self.runtime.is_own_process_running()
    }

    pub fn is_running_or_pairing_handoff(&self) -> bool {
        if self.runtime.is_own_process_running() {
            return true;
        }
        !self.runtime.daemon_started.load(Ordering::SeqCst)
            && !self.runtime.daemon_failed.load(Ordering::SeqCst)
            && self.runtime.pairing_process.lock().unwrap().is_some()
    }

    pub fn has_session_lock_conflict(&self) -> bool {
        self.runtime.session_lock_conflict.load(Ordering::SeqCst)
    }

    pub fn clear_runtime_failures(&self) {
        self.runtime
            .session_lock_conflict
            .store(false, Ordering::SeqCst);
        self.runtime.daemon_failed.store(false, Ordering::SeqCst);
        self.runtime.pairing_failed.store(false, Ordering::SeqCst);
    }

    pub fn set_port(&self, port: u16) {
        self.runtime.set_port(port);
    }

    pub fn set_audio_quality(&self, quality: SoloistAudioQuality, explicit_change: bool) {
        self.runtime.set_audio_quality(quality, explicit_change);
    }

    pub fn restart_or_queue_for_quality_change(
        &self,
        is_premium: bool,
        api_key: &str,
    ) -> MoosyncResult<()> {
        process::restart_or_queue_for_quality_change(&self.runtime, is_premium, api_key)
    }

    pub fn start_pairing_mode(&self, is_premium: bool, api_key: &str) -> MoosyncResult<()> {
        process::start_pairing_mode(&self.runtime, is_premium, api_key)
    }

    pub fn poll_pairing_status(&self) -> MoosyncResult<bool> {
        process::poll_pairing_status(&self.runtime)
    }

    pub fn start_soloist(&self, is_premium: bool, api_key: &str) -> MoosyncResult<()> {
        let should_flush_play = process::start_soloist(&self.runtime, is_premium, api_key)?;
        if should_flush_play {
            let _ = self.play();
        }
        Ok(())
    }

    pub fn load_track(&self, src: &str, song: Option<&Song>) -> MoosyncResult<()> {
        let uri = resolve_spotify_uri(src, song);
        let song_id = resolve_song_id(&uri, song);
        {
            let mut session = self.runtime.session.lock().unwrap();
            session.pending_uri = Some(uri);
            session.pending_song_id = Some(song_id);
        }
        self.runtime.playback.lock().unwrap().on_load_track();
        emit_player_event(player_event::Event::Loading(LoadingEvent {}));
        Ok(())
    }

    pub fn set_audio_config(&self, gapless_enabled: bool) {
        self.runtime
            .gapless_enabled
            .store(gapless_enabled, Ordering::SeqCst);
    }

    pub fn queue_next_track(&self, src: &str, song: Option<&Song>) -> MoosyncResult<bool> {
        if !self.runtime.gapless_enabled.load(Ordering::SeqCst)
            || !self.runtime.is_active.load(Ordering::SeqCst)
            || self.runtime.pending_restart.load(Ordering::SeqCst)
        {
            return Ok(false);
        }
        let uri = resolve_spotify_uri(src, song);
        let song_id = resolve_song_id(&uri, song);
        if self.runtime.playback.lock().unwrap().queued_uri() == Some(uri.as_str()) {
            return Ok(true);
        }
        self.send_command(&SoloistWsCommand {
            uri: Some(&uri),
            ..SoloistWsCommand::new("add_to_queue")
        })?;
        self.runtime
            .playback
            .lock()
            .unwrap()
            .on_queue_next(&uri, Some(&song_id));
        Ok(true)
    }

    pub fn play(&self) -> MoosyncResult<()> {
        if !self.runtime.is_own_process_running() {
            self.runtime.clear_connection_state();
            let _ = process::recover_soloist(&self.runtime)?;
        }

        if self.runtime.ws.lock().unwrap().is_none()
            || self.runtime.awaiting_auth.load(Ordering::SeqCst)
        {
            if !self.runtime.is_own_process_running() {
                return Err(MoosyncError::String(
                    "Soloist WebSocket not connected".into(),
                ));
            }
            self.runtime.pending_play.store(true, Ordering::SeqCst);
            if self.runtime.ws.lock().unwrap().is_none()
                || self.runtime.awaiting_auth.load(Ordering::SeqCst)
            {
                return Ok(());
            }
            self.runtime.pending_play.store(false, Ordering::SeqCst);
        }

        if !self.runtime.is_active.load(Ordering::SeqCst) {
            self.runtime.playback.lock().unwrap().on_activate();
            self.send_command(&SoloistWsCommand::new("activate"))?;
            self.runtime.is_active.store(true, Ordering::SeqCst);
        }

        let (pending_uri, pending_song_id) = {
            let mut session = self.runtime.session.lock().unwrap();
            (session.pending_uri.take(), session.pending_song_id.take())
        };
        let (uri, song_id) = if pending_uri.is_some() {
            (pending_uri, pending_song_id)
        } else {
            let recovery_uri = self.runtime.playback.lock().unwrap().recovery_uri();
            (recovery_uri, None)
        };
        self.runtime
            .playback
            .lock()
            .unwrap()
            .on_play(uri.as_deref(), song_id.as_deref());
        self.send_command(&SoloistWsCommand {
            uri: uri.as_deref(),
            ..SoloistWsCommand::new("play")
        })?;
        emit_player_event(player_event::Event::Play(true));
        Ok(())
    }

    pub fn pause(&self) -> MoosyncResult<()> {
        self.runtime.playback.lock().unwrap().on_pause();
        self.send_command(&SoloistWsCommand::new("pause"))?;
        emit_player_event(player_event::Event::Pause(true));
        Ok(())
    }

    pub fn stop(&self) -> MoosyncResult<()> {
        self.runtime.pending_play.store(false, Ordering::SeqCst);
        {
            let mut session = self.runtime.session.lock().unwrap();
            session.pending_uri = None;
            session.pending_song_id = None;
        }
        self.runtime.playback.lock().unwrap().on_stop();
        self.send_command(&SoloistWsCommand::new("pause"))?;
        if let Err(err) = process::restart_soloist_if_pending(&self.runtime) {
            warn!("Failed to restart Spotify Soloist after stop: {err}");
        }
        Ok(())
    }

    pub fn seek(&self, position: Option<ProtoDuration>) -> MoosyncResult<()> {
        let ms = position
            .map(|d| (d.seconds as u64 * 1000) + (d.nanos as u64 / 1_000_000))
            .unwrap_or(0);

        self.runtime.playback.lock().unwrap().on_seek(ms);
        self.send_command(&SoloistWsCommand {
            position_ms: Some(ms),
            ..SoloistWsCommand::new("seek")
        })?;
        emit_player_event(player_event::Event::TimeUpdate(duration_to_proto(
            Duration::from_millis(ms),
        )));
        Ok(())
    }

    pub fn set_volume(&self, volume: u32) -> MoosyncResult<()> {
        self.send_command(&SoloistWsCommand {
            volume: Some(volume),
            ..SoloistWsCommand::new("set_volume")
        })
    }

    fn send_command(&self, cmd: &SoloistWsCommand) -> MoosyncResult<()> {
        if !self.runtime.is_own_process_running() {
            self.runtime.clear_connection_state();
            let _ = process::recover_soloist(&self.runtime)?;
        }

        match send_ws_command(&self.runtime, cmd) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                *self.runtime.ws.lock().unwrap() = None;
                self.runtime.is_active.store(false, Ordering::SeqCst);
                self.runtime.awaiting_auth.store(false, Ordering::SeqCst);
                if process::recover_soloist(&self.runtime).is_ok()
                    && self.runtime.ws.lock().unwrap().is_some()
                {
                    send_ws_command(&self.runtime, cmd)
                } else {
                    Err(first_err)
                }
            }
        }
    }
}

fn normalize_spotify_uri(raw: &str) -> Option<String> {
    if raw.starts_with("spotify:track:") {
        return Some(raw.to_string());
    }
    if let Some(stripped) = raw.strip_prefix("app.moosync.spotify:") {
        if stripped.starts_with("spotify:track:") {
            return Some(stripped.to_string());
        }
        return Some(format!("spotify:track:{stripped}"));
    }
    None
}

fn resolve_song_id(uri: &str, song: Option<&Song>) -> String {
    if let Some(id) = song
        .and_then(|s| s.song.as_ref())
        .and_then(|d| d.id.as_deref())
        .filter(|id| !id.is_empty())
    {
        return id.to_string();
    }
    uri_to_song_id(uri)
}

fn resolve_spotify_uri(src: &str, song: Option<&Song>) -> String {
    if let Some(uri) = normalize_spotify_uri(src) {
        return uri;
    }
    if let Some(id) = song
        .and_then(|s| s.song.as_ref())
        .and_then(|d| d.id.as_deref())
        && let Some(uri) = normalize_spotify_uri(id)
    {
        return uri;
    }
    src.to_string()
}
