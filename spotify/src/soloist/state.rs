use std::sync::atomic::{AtomicBool, Ordering};

use super::client::{
    SoloistPosition, SoloistTrackItem, SoloistWsEvent, SoloistWsResponse,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoloistAction {
    SendGetState,
    SendPause,
    EmitPlay,
    EmitPause,
    EmitLoading,
    EmitEnded(String),
    EmitTimeUpdate(u64),
}

pub fn uri_to_song_id(uri: &str) -> String {
    if let Some(raw_id) = uri.strip_prefix("spotify:track:") {
        return format!("app.moosync.spotify:{}", raw_id);
    }
    uri.to_string()
}

#[derive(Debug, Default)]
pub struct SoloistPlaybackState {
    expected_uri: Option<String>,
    expected_song_id: Option<String>,
    confirmed_uri: bool,
    queued_uri: Option<String>,
    queued_song_id: Option<String>,
    was_playing: bool,
    last_position_ms: u64,
    last_duration_ms: Option<u64>,
}

impl SoloistPlaybackState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_song_id(&self) -> Option<String> {
        self.expected_song_id
            .clone()
            .or_else(|| self.expected_uri.as_deref().map(uri_to_song_id))
            .filter(|id| !id.is_empty())
    }

    pub fn on_load_track(&mut self) {
        self.expected_uri = None;
        self.expected_song_id = None;
        self.confirmed_uri = false;
        self.was_playing = false;
        self.last_position_ms = 0;
        self.last_duration_ms = None;
    }

    pub fn on_play(&mut self, uri: Option<&str>, song_id: Option<&str>) {
        if let Some(track_uri) = uri {
            self.expected_uri = Some(track_uri.to_string());
            self.expected_song_id = Some(
                song_id
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| uri_to_song_id(track_uri)),
            );
            self.confirmed_uri = false;
            self.was_playing = false;
            self.last_position_ms = 0;
            self.last_duration_ms = None;
        }
    }

    pub fn on_queue_next(&mut self, uri: &str, song_id: Option<&str>) {
        self.queued_uri = Some(uri.to_string());
        self.queued_song_id = Some(
            song_id
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| uri_to_song_id(uri)),
        );
    }

    pub fn on_seek(&mut self, position_ms: u64) {
        self.last_position_ms = position_ms;
    }

    pub fn on_stop(&mut self) {
        self.reset_playback();
    }

    fn reset_playback(&mut self) {
        self.expected_uri = None;
        self.expected_song_id = None;
        self.confirmed_uri = false;
        self.queued_uri = None;
        self.queued_song_id = None;
        self.was_playing = false;
        self.last_position_ms = 0;
        self.last_duration_ms = None;
    }

    fn emit_ended(&mut self, actions: &mut Vec<SoloistAction>) {
        let ended_id = self.current_song_id();
        self.reset_playback();
        if let Some(id) = ended_id {
            actions.push(SoloistAction::EmitEnded(id));
        }
    }

    fn is_end_of_track_position(&self, pos_ms: u64) -> bool {
        if let Some(dur) = self.last_duration_ms
            && dur > 0
        {
            return pos_ms.saturating_add(1500) >= dur
                || (pos_ms == 0 && self.last_position_ms.saturating_add(3000) >= dur);
        }
        pos_ms == 0 && self.last_position_ms > 0
    }

    fn check_track_item(
        &mut self,
        item: Option<&SoloistTrackItem>,
        allow_none_end: bool,
        actions: &mut Vec<SoloistAction>,
    ) -> bool {
        if let Some(track) = item {
            if let Some(uri) = track.uri.as_deref() {
                if self.expected_uri.as_deref() == Some(uri) {
                    self.confirmed_uri = true;
                    if track.duration_ms.is_some() {
                        self.last_duration_ms = track.duration_ms;
                    }
                } else if self.confirmed_uri {
                    let was_queued = self.queued_uri.as_deref() == Some(uri);
                    if !was_queued {
                        actions.push(SoloistAction::SendPause);
                    }
                    self.emit_ended(actions);
                    return true;
                }
            }
        } else if allow_none_end && self.confirmed_uri && self.was_playing {
            self.emit_ended(actions);
            return true;
        }
        false
    }

    fn check_status_end(
        &mut self,
        status: Option<&str>,
        position: Option<&SoloistPosition>,
        actions: &mut Vec<SoloistAction>,
    ) -> bool {
        if self.confirmed_uri && self.was_playing {
            match status {
                Some("stopped") => {
                    self.emit_ended(actions);
                    return true;
                }
                Some("paused") => {
                    let pos_ms = position
                        .map(|p| p.position_ms)
                        .unwrap_or(self.last_position_ms);
                    if self.is_end_of_track_position(pos_ms) {
                        self.emit_ended(actions);
                        return true;
                    }
                }
                _ => {}
            }
        }
        if status == Some("playing") && self.confirmed_uri {
            self.was_playing = true;
        }
        false
    }

    fn apply_active_state(
        &mut self,
        active: Option<bool>,
        is_active: &AtomicBool,
        actions: &mut Vec<SoloistAction>,
    ) -> bool {
        match active {
            Some(false) => {
                is_active.store(false, Ordering::SeqCst);
                self.was_playing = false;
                actions.push(SoloistAction::EmitPause);
                false
            }
            Some(true) => {
                is_active.store(true, Ordering::SeqCst);
                true
            }
            None => is_active.load(Ordering::SeqCst),
        }
    }

    fn apply_playback_status(
        status: Option<&str>,
        is_active: bool,
        actions: &mut Vec<SoloistAction>,
    ) {
        match status {
            Some("paused") => actions.push(SoloistAction::EmitPause),
            Some("buffering") => actions.push(SoloistAction::EmitLoading),
            Some("playing") if is_active => actions.push(SoloistAction::EmitPlay),
            _ => {}
        }
    }

    fn record_position(&mut self, position: Option<&SoloistPosition>, actions: &mut Vec<SoloistAction>) {
        if let Some(pos) = position {
            self.last_position_ms = pos.position_ms;
            actions.push(SoloistAction::EmitTimeUpdate(pos.position_ms));
        }
    }

    pub fn handle_response(
        &mut self,
        resp: SoloistWsResponse,
        is_active: &AtomicBool,
        expected_device_name: &str,
    ) -> Vec<SoloistAction> {
        let mut actions = Vec::new();
        match resp {
            SoloistWsResponse::Event(SoloistWsEvent::AuthState {
                logged_in,
                device_name,
                is_active: active,
            }) => {
                if !is_valid_device_name(device_name.as_deref(), expected_device_name) {
                    return actions;
                }
                if !logged_in {
                    actions.push(SoloistAction::SendGetState);
                    return actions;
                }
                self.apply_active_state(active, is_active, &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::PlaybackState {
                device_name,
                is_active: active,
                logged_in,
                status,
                item,
                position,
                ..
            }) => {
                if !is_valid_device_name(device_name.as_deref(), expected_device_name) {
                    return actions;
                }
                if logged_in == Some(false) {
                    actions.push(SoloistAction::SendGetState);
                    return actions;
                }
                if self.check_track_item(item.as_ref(), false, &mut actions) {
                    return actions;
                }
                if self.check_status_end(status.as_deref(), position.as_ref(), &mut actions) {
                    return actions;
                }
                let currently_active = self.apply_active_state(active, is_active, &mut actions);
                Self::apply_playback_status(status.as_deref(), currently_active, &mut actions);
                self.record_position(position.as_ref(), &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::PlaybackChanged {
                status,
                is_active: active,
                position,
                item,
            }) => {
                if self.check_track_item(item.as_ref(), false, &mut actions) {
                    return actions;
                }
                if self.check_status_end(status.as_deref(), position.as_ref(), &mut actions) {
                    return actions;
                }
                let currently_active = self.apply_active_state(active, is_active, &mut actions);
                Self::apply_playback_status(status.as_deref(), currently_active, &mut actions);
                self.record_position(position.as_ref(), &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::DeviceChanged {
                device_name,
                is_active: active,
            }) => {
                if !is_valid_device_name(device_name.as_deref(), expected_device_name) {
                    return actions;
                }
                self.apply_active_state(active, is_active, &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::PositionSync { position }) => {
                self.record_position(Some(&position), &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::TrackChanged { item, position }) => {
                if self.check_track_item(item.as_ref(), true, &mut actions) {
                    return actions;
                }
                self.record_position(position.as_ref(), &mut actions);
            }
            SoloistWsResponse::Event(
                SoloistWsEvent::ContextChanged { .. }
                | SoloistWsEvent::OptionsChanged { .. }
                | SoloistWsEvent::QueueChanged {}
                | SoloistWsEvent::VolumeChanged { .. }
                | SoloistWsEvent::Unknown,
            ) => {}
            SoloistWsResponse::Snapshot(snap) => {
                if !is_valid_device_name(snap.device_name.as_deref(), expected_device_name) {
                    return actions;
                }
                if snap.logged_in == Some(false) {
                    actions.push(SoloistAction::SendGetState);
                    return actions;
                }
                if self.check_track_item(snap.item.as_ref(), false, &mut actions) {
                    return actions;
                }
                if self.check_status_end(
                    snap.status.as_deref(),
                    snap.position.as_ref(),
                    &mut actions,
                ) {
                    return actions;
                }
                let currently_active =
                    self.apply_active_state(snap.is_active, is_active, &mut actions);
                Self::apply_playback_status(
                    snap.status.as_deref(),
                    currently_active,
                    &mut actions,
                );
                self.record_position(snap.position.as_ref(), &mut actions);
            }
        }
        actions
    }
}

fn is_valid_device_name(device_name: Option<&str>, expected: &str) -> bool {
    match device_name {
        Some(name) if name != expected => false,
        _ => true,
    }
}
