//! Playback event reporting (start, progress, seek, stop) for Jellyfin/Emby.

use moosync_edk::{
    MoosyncResult,
    api::PlayerEvents,
    types::{PlayerState, PlayerStateChangedRequest, SeekedRequest, SongChangedRequest},
    warn,
};

use crate::{ActivePlayback, JellyfinExtension};
use crate::mapper::{self, is_jellyfin_id, strip_item_id};

impl PlayerEvents for JellyfinExtension {
    fn song_changed(&self, req: SongChangedRequest) -> MoosyncResult<()> {
        let (prev, settings) = {
            let mut state = self.state.lock().unwrap();
            (state.playback.take(), state.settings.clone())
        };
        if !settings.playback_reporting {
            return Ok(());
        }
        let client = self.client.lock().unwrap();
        if client.session.is_none() {
            return Ok(());
        }
        if let Some(p) = prev
            && let Err(err) =
                client.report_playback_stopped(&p.item_id, &p.play_session_id, p.last_position_ticks)
        {
            warn!("Failed to report playback stopped: {err}");
        }
        let Some(song) = req.song.and_then(|s| s.song) else {
            return Ok(());
        };
        let raw = song.id.unwrap_or_default();
        if !is_jellyfin_id(&raw)
            && !song
                .extension
                .as_deref()
                .is_some_and(|e| e.contains("jellyfin"))
        {
            return Ok(());
        }
        let item_id = strip_item_id(&raw);
        if item_id.is_empty() {
            return Ok(());
        }
        let play_session_id = {
            let mut state = self.state.lock().unwrap();
            state.session_seq += 1;
            format!("moosync-jf-{}", state.session_seq)
        };
        if let Err(err) =
            client.report_playback_start(&item_id, &play_session_id, settings.audio_quality)
        {
            warn!("Failed to report playback start: {err}");
        }
        self.state.lock().unwrap().playback = Some(ActivePlayback {
            item_id,
            play_session_id,
            is_paused: false,
            last_position_ticks: 0,
        });
        Ok(())
    }

    fn player_state_changed(&self, req: PlayerStateChangedRequest) -> MoosyncResult<()> {
        if !self.state.lock().unwrap().settings.playback_reporting {
            return Ok(());
        }
        let player_state = PlayerState::try_from(req.state).unwrap_or(PlayerState::Stopped);
        let client = self.client.lock().unwrap();
        if client.session.is_none() {
            return Ok(());
        }
        let mut state = self.state.lock().unwrap();
        let Some(pb) = state.playback.as_mut() else {
            return Ok(());
        };
        match player_state {
            PlayerState::Playing | PlayerState::Paused => {
                pb.is_paused = matches!(player_state, PlayerState::Paused);
                if let Err(err) = client.report_playback_progress(
                    &pb.item_id,
                    &pb.play_session_id,
                    pb.last_position_ticks,
                    pb.is_paused,
                ) {
                    warn!("Failed to report playback progress: {err}");
                }
            }
            PlayerState::Ended | PlayerState::Stopped => {
                let ended = pb.clone();
                state.playback = None;
                if let Err(err) = client.report_playback_stopped(
                    &ended.item_id,
                    &ended.play_session_id,
                    ended.last_position_ticks,
                ) {
                    warn!("Failed to report playback stopped: {err}");
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn seeked(&self, req: SeekedRequest) -> MoosyncResult<()> {
        if !self.state.lock().unwrap().settings.playback_reporting {
            return Ok(());
        }
        let client = self.client.lock().unwrap();
        if client.session.is_none() {
            return Ok(());
        }
        let mut state = self.state.lock().unwrap();
        let Some(pb) = state.playback.as_mut() else {
            return Ok(());
        };
        pb.last_position_ticks = mapper::secs_to_ticks(req.position);
        if let Err(err) = client.report_playback_progress(
            &pb.item_id,
            &pb.play_session_id,
            pb.last_position_ticks,
            pb.is_paused,
        ) {
            warn!("Failed to report playback seek: {err}");
        }
        Ok(())
    }
}
