use std::sync::atomic::{AtomicBool, Ordering};

use super::protocol::{
    SoloistPosition, SoloistTrackItem, SoloistWsEvent, SoloistWsResponse,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoloistAction {
    SendPause,
    DeferPlayUntilAuth,
    FlushPendingPlay,
    EmitPlay,
    EmitPause,
    EmitLoading,
    EmitEnded(String),
    EmitTimeUpdate(u64),
}

pub fn uri_to_song_id(uri: &str) -> String {
    if uri.starts_with("app.moosync.spotify:") {
        return uri.to_string();
    }
    if uri.starts_with("spotify:track:") {
        return format!("app.moosync.spotify:{uri}");
    }
    uri.to_string()
}

#[derive(Debug, Default)]
pub struct SoloistPlaybackState {
    expected_uri: Option<String>,
    expected_song_id: Option<String>,
    actual_uri: Option<String>,
    confirmed_uri: bool,
    queued_uri: Option<String>,
    queued_song_id: Option<String>,
    activating: bool,
    was_playing: bool,
    play_requested: bool,
    last_status_playing: bool,
    last_position_ms: u64,
    last_duration_ms: Option<u64>,
}

impl SoloistPlaybackState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_playing(&self) -> bool {
        (self.last_status_playing || self.play_requested) && self.expected_uri.is_some()
    }

    pub fn current_song_id(&self) -> Option<String> {
        self.expected_song_id
            .clone()
            .or_else(|| self.expected_uri.as_deref().map(uri_to_song_id))
            .filter(|id| !id.is_empty())
    }

    pub fn queued_uri(&self) -> Option<&str> {
        self.queued_uri.as_deref()
    }

    pub fn recovery_uri(&self) -> Option<String> {
        let expected = self.expected_uri.as_deref()?;
        (self.actual_uri.as_deref() != Some(expected)).then(|| expected.to_string())
    }

    pub fn on_activate(&mut self) {
        self.activating = true;
    }

    pub fn on_load_track(&mut self) {
        self.expected_uri = None;
        self.expected_song_id = None;
        self.confirmed_uri = false;
        self.queued_uri = None;
        self.queued_song_id = None;
        self.was_playing = false;
        self.play_requested = false;
        self.last_status_playing = false;
        self.last_position_ms = 0;
        self.last_duration_ms = None;
    }

    pub fn on_play(&mut self, uri: Option<&str>, song_id: Option<&str>) {
        self.play_requested = true;
        if let Some(track_uri) = uri {
            let same_expected = self.expected_uri.as_deref() == Some(track_uri);
            self.expected_uri = Some(track_uri.to_string());
            self.expected_song_id = Some(
                song_id
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .or_else(|| same_expected.then(|| self.expected_song_id.clone()).flatten())
                    .unwrap_or_else(|| uri_to_song_id(track_uri)),
            );
            self.confirmed_uri = false;
            self.queued_uri = None;
            self.queued_song_id = None;
            self.was_playing = false;
            self.last_status_playing = false;
            self.last_position_ms = 0;
            self.last_duration_ms = None;
        }
    }

    pub fn on_pause(&mut self) {
        self.play_requested = false;
        self.last_status_playing = false;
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
        self.activating = false;
    }

    pub fn on_disconnect(&mut self) {
        self.actual_uri = None;
        self.confirmed_uri = false;
        self.was_playing = false;
        self.play_requested = false;
        self.last_status_playing = false;
        self.activating = false;
    }

    fn reset_playback(&mut self) {
        self.expected_uri = None;
        self.expected_song_id = None;
        self.confirmed_uri = false;
        self.queued_uri = None;
        self.queued_song_id = None;
        self.was_playing = false;
        self.play_requested = false;
        self.last_status_playing = false;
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

    fn update_actual_uri(&mut self, item: Option<&SoloistTrackItem>) -> Option<String> {
        let Some(track) = item else {
            return None;
        };
        let uri = track
            .uri
            .as_deref()
            .filter(|u| !u.is_empty())
            .map(str::to_string);
        self.actual_uri = uri.clone();
        uri
    }

    fn check_track_item(
        &mut self,
        item: Option<&SoloistTrackItem>,
        allow_none_end: bool,
        should_enforce_mismatch: bool,
        actions: &mut Vec<SoloistAction>,
    ) -> bool {
        let item_uri = self.update_actual_uri(item);
        if self.expected_uri.is_none() {
            return false;
        }
        if let Some(uri) = item_uri {
            if self.expected_uri.as_deref() == Some(uri.as_str()) {
                self.confirmed_uri = true;
                if let Some(dur) = item.and_then(|t| t.duration_ms) {
                    self.last_duration_ms = Some(dur);
                }
            } else if self.confirmed_uri && should_enforce_mismatch {
                if self.queued_uri.as_deref() != Some(uri.as_str()) {
                    actions.push(SoloistAction::SendPause);
                }
                self.emit_ended(actions);
                return true;
            }
        } else if allow_none_end && self.confirmed_uri && self.was_playing && should_enforce_mismatch
        {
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
        if matches!(status, Some("stopped") | Some("idle")) {
            self.actual_uri = None;
        }
        if self.expected_uri.is_none() {
            return false;
        }
        if self.confirmed_uri && self.was_playing {
            match status {
                Some("stopped") | Some("idle") => {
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
        match status {
            Some("playing") => {
                self.last_status_playing = true;
                if self.confirmed_uri {
                    self.was_playing = true;
                }
            }
            Some("paused" | "stopped" | "idle") => {
                self.last_status_playing = false;
                self.play_requested = false;
            }
            Some("buffering") => {
                self.last_status_playing = false;
            }
            _ => {}
        }
        false
    }

    fn apply_logged_in(
        logged_in: Option<bool>,
        awaiting_auth: &AtomicBool,
        from_auth_event: bool,
        actions: &mut Vec<SoloistAction>,
    ) -> bool {
        match logged_in {
            Some(true) => {
                let was_awaiting = awaiting_auth.swap(false, Ordering::SeqCst);
                if was_awaiting || from_auth_event {
                    actions.push(SoloistAction::FlushPendingPlay);
                }
                true
            }
            Some(false) => {
                awaiting_auth.store(true, Ordering::SeqCst);
                false
            }
            None => !awaiting_auth.load(Ordering::SeqCst),
        }
    }

    fn apply_active_state(
        &mut self,
        active: Option<bool>,
        from_device_changed: bool,
        is_active: &AtomicBool,
        actions: &mut Vec<SoloistAction>,
    ) -> bool {
        match active {
            Some(false) => {
                if !from_device_changed && self.activating {
                    return true;
                }
                self.activating = false;
                let was_active = is_active.swap(false, Ordering::SeqCst);
                self.was_playing = false;
                self.play_requested = false;
                self.last_status_playing = false;
                if was_active && self.expected_uri.is_some() {
                    actions.push(SoloistAction::EmitPause);
                }
                false
            }
            Some(true) => {
                let was_activating = self.activating;
                self.activating = false;
                is_active.store(true, Ordering::SeqCst);
                if from_device_changed
                    && was_activating
                    && self.expected_uri.is_some()
                    && self.last_status_playing
                {
                    actions.push(SoloistAction::EmitPlay);
                }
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

    fn record_position(
        &mut self,
        position: Option<&SoloistPosition>,
        actions: &mut Vec<SoloistAction>,
    ) {
        if self.expected_uri.is_none() {
            return;
        }
        if let Some(pos) = position {
            self.last_position_ms = pos.position_ms;
            actions.push(SoloistAction::EmitTimeUpdate(pos.position_ms));
        }
    }

    fn apply_playback_update(
        &mut self,
        item: Option<&SoloistTrackItem>,
        status: Option<&str>,
        position: Option<&SoloistPosition>,
        active: Option<bool>,
        is_active: &AtomicBool,
        actions: &mut Vec<SoloistAction>,
    ) {
        let enforce_mismatch = match active {
            Some(false) => self.activating,
            Some(true) => true,
            None => is_active.load(Ordering::SeqCst) || self.activating,
        };
        if self.check_track_item(item, false, enforce_mismatch, actions) {
            return;
        }
        if self.check_status_end(status, position, actions) {
            return;
        }
        let currently_active = self.apply_active_state(active, false, is_active, actions);
        if self.expected_uri.is_none() || !currently_active {
            return;
        }
        Self::apply_playback_status(status, currently_active, actions);
        self.record_position(position, actions);
    }

    pub fn handle_response(
        &mut self,
        resp: SoloistWsResponse,
        is_active: &AtomicBool,
        awaiting_auth: &AtomicBool,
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
                if !Self::apply_logged_in(Some(logged_in), awaiting_auth, true, &mut actions) {
                    return actions;
                }
                self.apply_active_state(active, false, is_active, &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::PlaybackState {
                device_name,
                is_active: active,
                logged_in,
                status,
                item,
                position,
            }) => {
                if !is_valid_device_name(device_name.as_deref(), expected_device_name) {
                    return actions;
                }
                if !Self::apply_logged_in(logged_in, awaiting_auth, false, &mut actions)
                    && logged_in.is_some()
                {
                    return actions;
                }
                self.apply_playback_update(
                    item.as_ref(),
                    status.as_deref(),
                    position.as_ref(),
                    active,
                    is_active,
                    &mut actions,
                );
            }
            SoloistWsResponse::Event(SoloistWsEvent::PlaybackChanged {
                status,
                is_active: active,
                position,
                item,
            }) => {
                self.apply_playback_update(
                    item.as_ref(),
                    status.as_deref(),
                    position.as_ref(),
                    active,
                    is_active,
                    &mut actions,
                );
            }
            SoloistWsResponse::Event(SoloistWsEvent::DeviceChanged {
                device_name,
                is_active: active,
            }) => {
                if !is_valid_device_name(device_name.as_deref(), expected_device_name) {
                    return actions;
                }
                self.apply_active_state(active, true, is_active, &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::PositionSync { position }) => {
                if is_active.load(Ordering::SeqCst) || self.activating {
                    self.record_position(Some(&position), &mut actions);
                }
            }
            SoloistWsResponse::Event(SoloistWsEvent::TrackChanged { item, position }) => {
                let enforce_mismatch = is_active.load(Ordering::SeqCst) || self.activating;
                if self.check_track_item(item.as_ref(), true, enforce_mismatch, &mut actions) {
                    return actions;
                }
                self.record_position(position.as_ref(), &mut actions);
            }
            SoloistWsResponse::Event(SoloistWsEvent::Error { message }) => {
                if message
                    .as_deref()
                    .is_some_and(|msg| msg.to_ascii_lowercase().contains("requires authentication"))
                {
                    awaiting_auth.store(true, Ordering::SeqCst);
                    is_active.store(false, Ordering::SeqCst);
                    self.activating = false;
                    self.confirmed_uri = false;
                    self.was_playing = false;
                    if self.expected_uri.is_some() {
                        actions.push(SoloistAction::DeferPlayUntilAuth);
                    }
                }
            }
            SoloistWsResponse::Event(SoloistWsEvent::Unknown) => {}
            SoloistWsResponse::Snapshot(snap) => {
                if !is_valid_device_name(snap.device_name.as_deref(), expected_device_name) {
                    return actions;
                }
                if !Self::apply_logged_in(snap.logged_in, awaiting_auth, false, &mut actions)
                    && snap.logged_in.is_some()
                {
                    return actions;
                }
                self.apply_playback_update(
                    snap.item.as_ref(),
                    snap.status.as_deref(),
                    snap.position.as_ref(),
                    snap.is_active,
                    is_active,
                    &mut actions,
                );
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
