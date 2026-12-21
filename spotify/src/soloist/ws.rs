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

use super::protocol::{SoloistWsCommand, SoloistWsResponse};
use super::runtime::{SOLOIST_DEVICE_NAME, SoloistRuntime};
use super::state::SoloistAction;

pub(super) fn emit_player_event(event: player_event::Event) {
    let _ = notify_player_event(NotifyPlayerEventRequest {
        event: Some(PlayerEvent { event: Some(event) }),
    });
}

pub(super) fn send_ws_command(runtime: &SoloistRuntime, cmd: &SoloistWsCommand) -> MoosyncResult<()> {
    let guard = runtime.ws.lock().unwrap();
    let client = guard
        .as_ref()
        .ok_or_else(|| MoosyncError::String("Soloist WebSocket not connected".into()))?;
    let payload = serde_json::to_string(cmd)
        .map_err(|e| MoosyncError::String(format!("Serialization error: {e}")))?;
    client.send_text(payload)?;
    Ok(())
}

fn execute_soloist_actions(
    actions: Vec<SoloistAction>,
    client: &WebSocketClient,
    status_cmd: &str,
    pause_cmd: &str,
) {
    for action in actions {
        match action {
            SoloistAction::SendGetState => {
                let _ = client.send_text(status_cmd);
            }
            SoloistAction::SendPause => {
                let _ = client.send_text(pause_cmd);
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
            }
            SoloistAction::EmitTimeUpdate(ms) => {
                emit_player_event(player_event::Event::TimeUpdate(duration_to_proto(
                    Duration::from_millis(ms),
                )));
            }
        }
    }
}

fn handle_ws_message(
    text: &str,
    client: &WebSocketClient,
    status_cmd: &str,
    pause_cmd: &str,
    runtime: &SoloistRuntime,
) {
    let Ok(resp) = serde_json::from_str::<SoloistWsResponse>(text) else {
        return;
    };
    let actions =
        runtime
            .playback
            .lock()
            .unwrap()
            .handle_response(resp, &runtime.is_active, SOLOIST_DEVICE_NAME);
    execute_soloist_actions(actions, client, status_cmd, pause_cmd);
}

pub(super) fn connect_socket_once(runtime: &Arc<SoloistRuntime>, port: u16) -> MoosyncResult<()> {
    let ws_url = format!("ws://127.0.0.1:{port}");
    info!("Connecting to Soloist WebSocket at {ws_url}");

    let status_cmd = serde_json::to_string(&SoloistWsCommand::new("get_state"))
        .map_err(|e| MoosyncError::String(e.to_string()))?;
    let pause_cmd = serde_json::to_string(&SoloistWsCommand::new("pause"))
        .map_err(|e| MoosyncError::String(e.to_string()))?;

    let client = WebSocketClient::connect(&ws_url)?;
    let client_for_msg = client.clone();
    let runtime_for_msg = Arc::clone(runtime);
    let status_cmd_for_msg = status_cmd.clone();
    client.on_message(move |msg| {
        if let WebSocketMessage::Text(text) = msg {
            info!("Received msg from Soloist WebSocket: {text}");
            handle_ws_message(
                &text,
                &client_for_msg,
                &status_cmd_for_msg,
                &pause_cmd,
                &runtime_for_msg,
            );
        }
    });

    let runtime_for_close = Arc::clone(runtime);
    client.on_close(move |event| {
        warn!("Soloist WebSocket closed: {:?}", event);
        *runtime_for_close.ws.lock().unwrap() = None;
        runtime_for_close.is_active.store(false, Ordering::SeqCst);
    });

    client.send_text(&status_cmd)?;
    *runtime.ws.lock().unwrap() = Some(client);
    Ok(())
}
