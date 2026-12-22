use std::sync::atomic::AtomicBool;

#[path = "../src/soloist/protocol.rs"]
mod protocol;
#[path = "../src/soloist/state.rs"]
mod state;

use protocol::SoloistWsResponse;
use state::{SoloistAction, SoloistPlaybackState, uri_to_song_id};

const DEVICE: &str = "Moosync";

fn parse_event(json: &str) -> SoloistWsResponse {
    serde_json::from_str(json).expect("valid SoloistWsResponse json")
}

#[test]
fn test_auto_advance_to_unqueued_track_pauses_and_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":1000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"track_changed","item":{"uri":"spotify:track:track_b","duration_ms":200000},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![
            SoloistAction::SendPause,
            SoloistAction::EmitEnded("app.moosync.spotify:spotify:track:track_a".to_string()),
        ]
    );
}

#[test]
fn test_playback_changed_to_unqueued_track_pauses_and_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":true,"logged_in":true,"status":"playing","item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":5000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_b","duration_ms":210000},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![
            SoloistAction::SendPause,
            SoloistAction::EmitEnded("app.moosync.spotify:spotify:track:track_a".to_string()),
        ]
    );
}

#[test]
fn test_stale_previous_track_event_before_confirmation_does_not_emit_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_b"), None);

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179000}}"#,
        ),
        &is_active,
        &is_logged_in,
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
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179500}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"stopped","is_active":true,"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:spotify:track:track_a".to_string()
        )]
    );
}

#[test]
fn test_paused_status_at_track_end_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"paused","is_active":true,"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:spotify:track:track_a".to_string()
        )]
    );
}

#[test]
fn test_user_pause_mid_track_emits_pause_not_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":60000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"paused","is_active":true,"position":{"position_ms":60500}}"#,
        ),
        &is_active,
        &is_logged_in,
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
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":170000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    state.on_queue_next("spotify:track:track_b", None);

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"track_changed","item":{"uri":"spotify:track:track_b","duration_ms":200000},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:spotify:track:track_a".to_string()
        )]
    );
}

#[test]
fn test_snapshot_response_emits_play_and_time_update() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(false);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);

    let actions = state.handle_response(
        parse_event(
            r#"{"device_name":"Moosync","is_active":true,"logged_in":true,"status":"playing","item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":4200}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitPlay, SoloistAction::EmitTimeUpdate(4200)]
    );
}

#[test]
fn test_uri_to_song_id_preserves_spotify_track_prefix_and_is_idempotent() {
    assert_eq!(
        uri_to_song_id("spotify:track:3rYZNvm6IXPIPIx9BPBQ18"),
        "app.moosync.spotify:spotify:track:3rYZNvm6IXPIPIx9BPBQ18"
    );
    assert_eq!(
        uri_to_song_id("app.moosync.spotify:spotify:track:3rYZNvm6IXPIPIx9BPBQ18"),
        "app.moosync.spotify:spotify:track:3rYZNvm6IXPIPIx9BPBQ18"
    );
    assert_eq!(
        uri_to_song_id("app.moosync.spotify:3rYZNvm6IXPIPIx9BPBQ18"),
        "app.moosync.spotify:3rYZNvm6IXPIPIx9BPBQ18"
    );
}

#[test]
fn test_idle_status_at_end_emits_ended() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(r#"{"type":"playback_changed","status":"idle"}"#),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:spotify:track:track_a".to_string()
        )]
    );
}

#[test]
fn test_idle_playback_state_with_empty_uri_emits_ended_without_pause() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":true,"logged_in":true,"status":"idle","item":{"uri":""},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        actions,
        vec![SoloistAction::EmitEnded(
            "app.moosync.spotify:spotify:track:track_a".to_string()
        )]
    );
}

#[test]
fn test_delayed_events_after_stop_emit_nothing() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":29000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    state.on_stop();

    let a1 = state.handle_response(
        parse_event(r#"{"type":"playback_changed","status":"paused"}"#),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let a2 = state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":true,"logged_in":true,"status":"paused","item":{"uri":"spotify:track:track_a"},"position":{"position_ms":29771}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let a3 = state.handle_response(
        parse_event(r#"{"type":"position_sync","position":{"position_ms":29771}}"#),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert!(a1.is_empty());
    assert!(a2.is_empty());
    assert!(a3.is_empty());
}

#[test]
fn test_delayed_events_after_ended_emit_nothing() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":179000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let ended = state.handle_response(
        parse_event(
            r#"{"type":"track_changed","item":{"uri":"spotify:track:track_b","duration_ms":200000},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let after_state = state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":true,"logged_in":true,"status":"buffering","item":{"uri":"spotify:track:track_b"},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let after_sync = state.handle_response(
        parse_event(r#"{"type":"position_sync","position":{"position_ms":0}}"#),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        ended,
        vec![
            SoloistAction::SendPause,
            SoloistAction::EmitEnded("app.moosync.spotify:spotify:track:track_a".to_string()),
        ]
    );
    assert!(after_state.is_empty());
    assert!(after_sync.is_empty());
}

#[test]
fn test_transient_inactive_during_activation_does_not_emit_pause() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(false);
    let is_logged_in = AtomicBool::new(false);
    state.on_activate();
    state.on_play(Some("spotify:track:track_a"), None);

    let buffering = state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":false,"logged_in":true,"status":"buffering","item":{"uri":"spotify:track:track_a"},"position":{"position_ms":18016}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let playing = state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":false,"logged_in":true,"status":"playing","item":{"uri":"spotify:track:track_a"},"position":{"position_ms":18016}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(
        buffering,
        vec![
            SoloistAction::EmitLoading,
            SoloistAction::EmitTimeUpdate(18016),
        ]
    );
    assert_eq!(
        playing,
        vec![
            SoloistAction::EmitPlay,
            SoloistAction::EmitTimeUpdate(18016),
        ]
    );
}

#[test]
fn test_device_became_active_after_activation_emits_play_if_playing() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(false);
    let is_logged_in = AtomicBool::new(false);
    state.on_activate();
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":false,"logged_in":true,"status":"playing","item":{"uri":"spotify:track:track_a"},"position":{"position_ms":18016}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(r#"{"type":"device_changed","device_name":"Moosync","is_active":true}"#),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(actions, vec![SoloistAction::EmitPlay]);
    assert!(is_active.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn test_device_changed_inactive_emits_pause_without_eager_recovery() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":15000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    let actions = state.handle_response(
        parse_event(r#"{"type":"device_changed","device_name":"Moosync","is_active":false}"#),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let other_device = state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":false,"logged_in":true,"status":"playing","item":{"uri":"spotify:track:track_b"},"position":{"position_ms":500}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );

    assert_eq!(actions, vec![SoloistAction::EmitPause]);
    assert!(!is_active.load(std::sync::atomic::Ordering::SeqCst));
    assert!(other_device.is_empty());
    assert_eq!(
        state.recovery_uri().as_deref(),
        Some("spotify:track:track_a")
    );
}

#[test]
fn test_recovery_uri_returns_expected_when_actual_mismatched_or_idle_and_none_when_matched() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let is_logged_in = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);

    let before_confirm = state.recovery_uri();

    state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":true,"logged_in":true,"status":"paused","item":{"uri":"spotify:track:track_a"},"position":{"position_ms":5000}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let when_matched = state.recovery_uri();

    state.handle_response(
        parse_event(
            r#"{"type":"playback_state","device_name":"Moosync","is_active":true,"logged_in":true,"status":"idle","item":{"uri":""},"position":{"position_ms":0}}"#,
        ),
        &is_active,
        &is_logged_in,
        DEVICE,
    );
    let when_idle = state.recovery_uri();

    assert_eq!(before_confirm.as_deref(), Some("spotify:track:track_a"));
    assert_eq!(when_matched, None);
    assert_eq!(when_idle.as_deref(), Some("spotify:track:track_a"));
}

#[test]
fn test_auth_state_logged_in_false_does_not_send_get_state_and_true_flushes_pending_play() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(false);
    let awaiting_auth = AtomicBool::new(false);

    let unauth = state.handle_response(
        parse_event(r#"{"type":"auth_state","logged_in":false,"is_active":false,"device_name":"Moosync"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    let awaiting_after_unauth = awaiting_auth.load(std::sync::atomic::Ordering::SeqCst);
    let authed = state.handle_response(
        parse_event(r#"{"type":"auth_state","logged_in":true,"is_active":false,"device_name":"Moosync"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    let authed_again = state.handle_response(
        parse_event(r#"{"type":"auth_state","logged_in":true,"is_active":false,"device_name":"Moosync"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );

    assert!(unauth.is_empty());
    assert!(awaiting_after_unauth);
    assert_eq!(authed, vec![SoloistAction::FlushPendingPlay]);
    assert!(!awaiting_auth.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(authed_again, vec![SoloistAction::FlushPendingPlay]);
}

#[test]
fn test_auth_required_error_defers_play_until_logged_in() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let awaiting_auth = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);

    let err_actions = state.handle_response(
        parse_event(r#"{"type":"error","message":"command requires authentication"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    let awaiting_after_err = awaiting_auth.load(std::sync::atomic::Ordering::SeqCst);
    let active_after_err = is_active.load(std::sync::atomic::Ordering::SeqCst);

    let authed_actions = state.handle_response(
        parse_event(r#"{"type":"auth_state","logged_in":true,"is_active":false,"device_name":"Moosync"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );

    assert_eq!(err_actions, vec![SoloistAction::DeferPlayUntilAuth]);
    assert!(awaiting_after_err);
    assert!(!active_after_err);
    assert_eq!(authed_actions, vec![SoloistAction::FlushPendingPlay]);
    assert!(!awaiting_auth.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(
        state.recovery_uri().as_deref(),
        Some("spotify:track:track_a")
    );
}

#[test]
fn test_position_sync_ignored_while_inactive() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(false);
    let awaiting_auth = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);

    let actions = state.handle_response(
        parse_event(r#"{"type":"position_sync","position":{"position_ms":12000}}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );

    assert!(actions.is_empty());
}

#[test]
fn test_on_disconnect_clears_actual_uri_so_recovery_sends_expected_uri() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let awaiting_auth = AtomicBool::new(false);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000},"position":{"position_ms":5000}}"#,
        ),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    assert_eq!(state.recovery_uri(), None);

    state.on_disconnect();

    assert_eq!(
        state.recovery_uri().as_deref(),
        Some("spotify:track:track_a")
    );
}

#[test]
fn test_is_playing_tracks_playback_lifecycle() {
    let mut state = SoloistPlaybackState::new();
    let is_active = AtomicBool::new(true);
    let awaiting_auth = AtomicBool::new(false);

    assert!(!state.is_playing());

    state.on_play(Some("spotify:track:track_a"), None);
    assert!(state.is_playing());

    state.handle_response(
        parse_event(r#"{"type":"playback_changed","status":"buffering"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    assert!(state.is_playing());

    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000}}"#,
        ),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    assert!(state.is_playing());

    state.on_pause();
    assert!(!state.is_playing());

    state.on_play(None, None);
    assert!(state.is_playing());

    state.handle_response(
        parse_event(r#"{"type":"playback_changed","status":"paused"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    assert!(!state.is_playing());

    state.on_play(Some("spotify:track:track_a"), None);
    assert!(state.is_playing());
    state.handle_response(
        parse_event(r#"{"type":"device_changed","is_active":false,"device_name":"Moosync"}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    assert!(!state.is_playing());

    is_active.store(true, std::sync::atomic::Ordering::SeqCst);
    state.on_play(Some("spotify:track:track_a"), None);
    state.handle_response(
        parse_event(
            r#"{"type":"playback_changed","status":"playing","is_active":true,"item":{"uri":"spotify:track:track_a","duration_ms":180000}}"#,
        ),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    assert!(state.is_playing());

    state.handle_response(
        parse_event(r#"{"type":"playback_changed","status":"idle","item":{"uri":""}}"#),
        &is_active,
        &awaiting_auth,
        DEVICE,
    );
    assert!(!state.is_playing());

    state.on_play(Some("spotify:track:track_b"), None);
    assert!(state.is_playing());
    state.on_stop();
    assert!(!state.is_playing());

    state.on_play(Some("spotify:track:track_c"), None);
    assert!(state.is_playing());
    state.on_disconnect();
    assert!(!state.is_playing());
}
