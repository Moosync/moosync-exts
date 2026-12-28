use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{duration_to_proto, notify_player_event},
    info,
    types::{
        LoadingEvent, NotifyPlayerEventRequest, PlayerEvent, WebSocketClient, WebSocketMessage,
        player_event,
    },
    warn,
};

use super::SoloistPlayer;
use super::protocol::{SoloistWsCommand, SoloistWsResponse};
use super::runtime::SOLOIST_DEVICE_NAME;
use super::state::SoloistAction;

pub(super) fn emit_player_event(event: player_event::Event) {
    let _ = notify_player_event(NotifyPlayerEventRequest {
        event: Some(PlayerEvent { event: Some(event) }),
    });
}

pub(super) fn send_ws_command(runtime: &SoloistPlayer, cmd: &SoloistWsCommand) -> MoosyncResult<()> {
    let guard = runtime.ws.lock().unwrap();
    let client = guard
        .as_ref()
        .ok_or_else(|| MoosyncError::String("Soloist WebSocket not connected".into()))?;
    let payload = serde_json::to_string(cmd)
        .map_err(|e| MoosyncError::String(format!("Serialization error: {e}")))?;
    client.send_text(payload)?;
    Ok(())
}

pub(super) fn flush_pending_play(runtime: &SoloistPlayer) {
    if runtime.awaiting_auth.load(Ordering::SeqCst) || runtime.ws.lock().unwrap().is_none() {
        return;
    }
    if !runtime.pending_play.swap(false, Ordering::SeqCst) {
        return;
    }
    if !runtime.is_active.load(Ordering::SeqCst) {
        runtime.playback.lock().unwrap().on_activate();
        if send_ws_command(runtime, &SoloistWsCommand::new("activate")).is_ok() {
            runtime.is_active.store(true, Ordering::SeqCst);
        }
    }
    let (pending_uri, pending_song_id) = {
        let mut session = runtime.session.lock().unwrap();
        (session.pending_uri.take(), session.pending_song_id.take())
    };
    let (uri, song_id) = if pending_uri.is_some() {
        (pending_uri, pending_song_id)
    } else {
        let recovery_uri = runtime.playback.lock().unwrap().recovery_uri();
        (recovery_uri, None)
    };
    runtime
        .playback
        .lock()
        .unwrap()
        .on_play(uri.as_deref(), song_id.as_deref());
    let play_cmd = SoloistWsCommand {
        uri: uri.as_deref(),
        ..SoloistWsCommand::new("play")
    };
    if send_ws_command(runtime, &play_cmd).is_ok() {
        emit_player_event(player_event::Event::Play(true));
    }
}

fn execute_soloist_actions(
    actions: Vec<SoloistAction>,
    client: &WebSocketClient,
    pause_cmd: &str,
    runtime: &Arc<SoloistPlayer>,
) {
    let mut track_ended = false;
    for action in actions {
        match action {
            SoloistAction::SendPause => {
                let _ = client.send_text(pause_cmd);
            }
            SoloistAction::DeferPlayUntilAuth => {
                runtime.pending_play.store(true, Ordering::SeqCst);
            }
            SoloistAction::FlushPendingPlay => {
                flush_pending_play(runtime);
            }
            SoloistAction::EmitPlay => emit_player_event(player_event::Event::Play(true)),
            SoloistAction::EmitPause => emit_player_event(player_event::Event::Pause(true)),
            SoloistAction::EmitLoading => {
                emit_player_event(player_event::Event::Loading(LoadingEvent {}));
            }
            SoloistAction::EmitEnded(song_id) => {
                if !song_id.is_empty() {
                    emit_player_event(player_event::Event::Ended(song_id));
                }
                track_ended = true;
            }
            SoloistAction::EmitTimeUpdate(ms) => {
                emit_player_event(player_event::Event::TimeUpdate(duration_to_proto(
                    Duration::from_millis(ms),
                )));
            }
        }
    }

    if track_ended
        && let Err(err) = super::process::restart_soloist_if_pending(runtime)
    {
        warn!("Failed to restart Spotify Soloist after track ended: {err}");
    }
}

fn handle_ws_message(
    text: &str,
    client: &WebSocketClient,
    pause_cmd: &str,
    runtime: &Arc<SoloistPlayer>,
) {
    let Ok(resp) = serde_json::from_str::<SoloistWsResponse>(text) else {
        return;
    };
    let actions = runtime.playback.lock().unwrap().handle_response(
        resp,
        &runtime.is_active,
        &runtime.awaiting_auth,
        SOLOIST_DEVICE_NAME,
    );
    execute_soloist_actions(actions, client, pause_cmd, runtime);
}

pub(super) fn connect_socket_once(runtime: &Arc<SoloistPlayer>, port: u16) -> MoosyncResult<()> {
    let ws_url = format!("ws://127.0.0.1:{port}");
    info!("Connecting to Soloist WebSocket at {ws_url}");

    let status_cmd = serde_json::to_string(&SoloistWsCommand::new("get_state"))
        .map_err(|e| MoosyncError::String(e.to_string()))?;
    let pause_cmd = serde_json::to_string(&SoloistWsCommand::new("pause"))
        .map_err(|e| MoosyncError::String(e.to_string()))?;

    let client = WebSocketClient::connect(&ws_url)?;
    let conn_id = client.connection_id;
    let client_for_msg = client.clone();
    let runtime_for_msg = Arc::clone(runtime);
    client.on_message(move |msg| {
        if !runtime_for_msg.is_current_ws(conn_id) {
            return;
        }
        if let WebSocketMessage::Text(text) = msg {
            info!("Received msg from Soloist WebSocket: {text}");
            handle_ws_message(
                &text,
                &client_for_msg,
                &pause_cmd,
                &runtime_for_msg,
            );
        }
    });

    let runtime_for_close = Arc::clone(runtime);
    client.on_close(move |event| {
        if !runtime_for_close.is_current_ws(conn_id) {
            return;
        }
        warn!("Soloist WebSocket closed: {:?}", event);
        *runtime_for_close.ws.lock().unwrap() = None;
        runtime_for_close.is_active.store(false, Ordering::SeqCst);
        runtime_for_close
            .awaiting_auth
            .store(false, Ordering::SeqCst);
        runtime_for_close.playback.lock().unwrap().on_disconnect();
    });

    client.send_text(&status_cmd)?;
    *runtime.ws.lock().unwrap() = Some(client);
    Ok(())
}
