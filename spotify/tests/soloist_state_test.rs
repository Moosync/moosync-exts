use std::sync::atomic::AtomicBool;

#[path = "../src/soloist/protocol.rs"]
mod protocol;
#[path = "../src/soloist/state.rs"]
mod state;

use protocol::SoloistWsResponse;
use state::{SoloistAction, SoloistPlaybackState};

const DEVICE: &str = "Moosync";

fn parse_event(json: &str) -> SoloistWsResponse {
    serde_json::from_str(json).expect("valid SoloistWsResponse json")
}

#[test]
fn test_auto_advance_to_unqueued_track_pauses_and_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":1000}}"#,
        ),
        &is_active,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"track_changed","item":{"uri":"spotify:track:track_b","duration_ms":200000},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![
            SoloistAction::SendPause,
            SoloistAction::EmitEnded("app.moosync.spotify:track_a".to_string()),
        ]
    );
}

#[test]
fn test_playback_changed_to_unqueued_track_pauses_and_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":true,"logged_in":true,"status":"playing","item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":5000}}"#,
        ),
        &is_active,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_b","duration_ms":210000},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![
            SoloistAction::SendPause,
            SoloistAction::EmitEnded("app.moosync.spotify:track_a".to_string()),
        ]
    );
}

#[test]
fn test_stale_previous_track_event_before_confirmation_does_not_emit_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    state.on_play(Some("spotify:track:track_b"), None);

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179000}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitPlay, SoloistAction::EmitTimeUpdate(179000)]
    );
}

#[test]
fn test_stopped_status_at_end_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179500}}"#,
        ),
        &is_active,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"stopped","is_active":true,"position":{"position_ms":0}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:track_a".to_string()
        )]
    );
}

#[test]
fn test_paused_status_at_track_end_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179000}}"#,
        ),
        &is_active,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"paused","is_active":true,"position":{"position_ms":0}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:track_a".to_string()
        )]
    );
}

#[test]
fn test_user_pause_mid_track_emits_pause_not_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":60000}}"#,
        ),
        &is_active,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"paused","is_active":true,"position":{"position_ms":60500}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitPause, SoloistAction::EmitTimeUpdate(60500)]
    );
}

#[test]
fn test_queued_next_track_transition_emits_ended_without_pause() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":170000}}"#,
        ),
        &is_active,
        DEVICE,
    );
    state.on_queue_next("spotify:track:track_b", None);

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"track_changed","item":{"uri":"spotify:track:track_b","duration_ms":200000},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:track_a".to_string()
        )]
    );
}

#[test]
fn test_snapshot_response_emits_play_and_time_update() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);

    let actions = state.handle_response(
        parse_event(
            r#"{"device_name":"Moosync","is_active":true,"logged_in":true,"status":"playing","item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":4200}}"#,
        ),
        &is_active,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitPlay, SoloistAction::EmitTimeUpdate(4200)]
    );
}
