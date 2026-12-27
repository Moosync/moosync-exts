use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{get_platform, spawn_process},
    info,
    types::ChildProcess,
    warn,
};

use crate::guidance::is_hash_mismatch_error;

use super::binary_paths::{
    SOLOIST_BIN_DIR, cleanup_all_soloist_binaries, spawn_with_hash_mismatch_retry,
};
use super::parser::{
    is_another_session_running, is_bind_failure, is_error_line, next_candidate_port,
    parse_listening_port,
};
use super::prefs::apply_audio_quality_prefs;
use super::provision::{
    SOLOIST_PROVISION_STATE, build_soloist_env, ensure_binary_downloaded, extract_aaudio_sink,
    refresh_soloist_binary, soloist_bin_path,
};
use super::runtime::{
    AAUDIO_SINK_BIN_PATH, EXPIRATION_EXIT_CODE, MAX_RESTART_ATTEMPTS, PW_ANDROID_SOCK_PATH,
    SOLOIST_CACHE_DIR, SOLOIST_DATA_DIR, SOLOIST_DEVICE_NAME, SoloistRuntime, SoloistStatus,
    cleanup_expired_binaries,
};
use super::ws::connect_socket_once;

struct DaemonContext {
    process_id: usize,
    runtime: Arc<SoloistRuntime>,
    connected: AtomicBool,
    bind_failed: AtomicBool,
    another_session_running: AtomicBool,
    last_error_line: Mutex<Option<String>>,
}

impl DaemonContext {
    fn is_current_process(&self) -> bool {
        let guard = self.runtime.process.lock().unwrap();
        guard.as_ref().is_some_and(|p| p.id == self.process_id)
    }

    fn on_output(&self, data: &[u8]) {
        if !self.is_current_process() {
            return;
        }
        let text = String::from_utf8_lossy(data);
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if is_bind_failure(trimmed) {
                self.handle_bind_failure(trimmed);
                continue;
            }
            if is_another_session_running(trimmed) {
                warn!("[soloist] existing session lock conflict detected: {trimmed}");
                self.another_session_running.store(true, Ordering::SeqCst);
                self.runtime
                    .session_lock_conflict
                    .store(true, Ordering::SeqCst);
                *self.last_error_line.lock().unwrap() = Some(trimmed.to_string());
                continue;
            }
            if let Some(parsed_port) = parse_listening_port(trimmed) {
                self.handle_listening_port(trimmed, parsed_port);
                continue;
            }
            if is_error_line(trimmed) {
                warn!("[soloist] {trimmed}");
                *self.last_error_line.lock().unwrap() = Some(trimmed.to_string());
            } else {
                info!("[soloist] {trimmed}");
            }
        }
    }

    fn handle_bind_failure(&self, line: &str) {
        warn!("[soloist] bind failure detected: {line}");
        self.bind_failed.store(true, Ordering::SeqCst);
        *self.last_error_line.lock().unwrap() = Some(line.to_string());
        // Drop any WebSocket that may have accidentally connected to another instance on this port.
        *self.runtime.ws.lock().unwrap() = None;
        self.runtime.is_active.store(false, Ordering::SeqCst);
        self.runtime.awaiting_auth.store(false, Ordering::SeqCst);
        self.connected.store(false, Ordering::SeqCst);
    }

    fn handle_listening_port(&self, line: &str, parsed_port: u16) {
        info!("[soloist] {line}");
        self.runtime.set_port(parsed_port);

        let needs_connect =
            !self.connected.load(Ordering::SeqCst) || self.runtime.ws.lock().unwrap().is_none();
        if needs_connect && connect_socket_once(&self.runtime, parsed_port).is_ok() {
            self.runtime.ws_ready.store(true, Ordering::SeqCst);
            self.connected.store(true, Ordering::SeqCst);
            self.runtime.restart_attempts.store(0, Ordering::SeqCst);
            self.runtime
                .session_lock_conflict
                .store(false, Ordering::SeqCst);
            self.runtime.session.lock().unwrap().is_paired = true;
            self.runtime
                .set_status(SoloistStatus::Connected("Paired and ready".into()));
        } else if self.runtime.ws.lock().unwrap().is_some() {
            self.runtime.ws_ready.store(true, Ordering::SeqCst);
        }
    }

    fn on_exit(&self, code: i32) {
        if !self.is_current_process() {
            return;
        }
        *self.runtime.process.lock().unwrap() = None;
        self.runtime.clear_connection_state();
        self.connected.store(false, Ordering::SeqCst);

        if code == EXPIRATION_EXIT_CODE {
            cleanup_expired_binaries();
            self.runtime.daemon_failed.store(true, Ordering::SeqCst);
            self.runtime.set_status(SoloistStatus::Error(
                "Spotify Soloist build expired (exit code 10).".into(),
            ));
            return;
        }

        if self.another_session_running.swap(false, Ordering::SeqCst) {
            self.runtime
                .session_lock_conflict
                .store(true, Ordering::SeqCst);
            self.runtime.daemon_failed.store(true, Ordering::SeqCst);
            let detail = self
                .last_error_line
                .lock()
                .unwrap()
                .as_ref()
                .map(|msg| format!(": {msg}"))
                .unwrap_or_default();
            self.runtime.set_status(SoloistStatus::Error(format!(
                "Spotify Soloist exited (code: {code}){detail}"
            )));
            return;
        }

        let attempts = self
            .runtime
            .restart_attempts
            .fetch_add(1, Ordering::SeqCst);
        let is_premium = self.runtime.last_is_premium.load(Ordering::SeqCst);
        let api_key = self.runtime.session.lock().unwrap().last_api_key.clone();

        if attempts < MAX_RESTART_ATTEMPTS && is_premium && !api_key.is_empty() {
            let bind_failed = self.bind_failed.swap(false, Ordering::SeqCst);
            let port = {
                let mut session = self.runtime.session.lock().unwrap();
                if bind_failed || code != 0 {
                    session.port = next_candidate_port(session.port);
                    warn!(
                        "Soloist exited (code: {code}); auto-restarting on port {} (attempt {}/{})",
                        session.port,
                        attempts + 1,
                        MAX_RESTART_ATTEMPTS
                    );
                }
                session.port
            };
            if let Err(err) = spawn_soloist_daemon(&self.runtime, port, &api_key, true, true) {
                self.runtime.daemon_failed.store(true, Ordering::SeqCst);
                self.runtime.set_status(SoloistStatus::Error(format!(
                    "Spotify Soloist exited (code: {code}) and restart failed: {err}"
                )));
            }
            return;
        }

        self.runtime.daemon_failed.store(true, Ordering::SeqCst);
        let detail = self
            .last_error_line
            .lock()
            .unwrap()
            .as_ref()
            .map(|msg| format!(": {msg}"))
            .unwrap_or_default();
        self.runtime.set_status(SoloistStatus::Error(format!(
            "Spotify Soloist exited (code: {code}){detail}"
        )));
    }
}

pub(super) fn spawn_soloist_process(
    args: &[&str],
    env: &HashMap<String, String>,
    allow_retry: bool,
) -> MoosyncResult<ChildProcess> {
    let allow_retry = {
        let state = SOLOIST_PROVISION_STATE.lock().unwrap();
        if let Some(Err(ref err)) = *state {
            return Err(MoosyncError::String(err.clone()));
        }
        allow_retry && state.is_none()
    };
    let result = spawn_with_hash_mismatch_retry(
        allow_retry,
        || {
            let bin_path = soloist_bin_path();
            spawn_process(&bin_path, args, env)
        },
        |err| is_hash_mismatch_error(&err.to_string()),
        || {
            warn!("Soloist binary hash mismatch; refreshing cached binary and retrying once");
            refresh_soloist_binary()
        },
        || {
            warn!("Soloist binary hash mismatch persisted after refresh; removing cached binaries");
            cleanup_all_soloist_binaries(Path::new(SOLOIST_BIN_DIR));
        },
    );
    if let Err(ref err) = result
        && is_hash_mismatch_error(&err.to_string())
    {
        *SOLOIST_PROVISION_STATE.lock().unwrap() = Some(Err(err.to_string()));
    }
    result
}

fn ensure_aaudio_sink_started(runtime: &Arc<SoloistRuntime>, allow_retry: bool) -> MoosyncResult<()> {
    let mut sink_guard = runtime.aaudio_process.lock().unwrap();
    if let Some(proc) = sink_guard.as_ref() {
        if proc.get_status().map(|(running, _)| running).unwrap_or(false) {
            return Ok(());
        }
        if let Some(old_sink) = sink_guard.take() {
            let _ = old_sink.kill();
        }
    }

    let args = ["--socket", PW_ANDROID_SOCK_PATH];
    let env = HashMap::new();
    info!("Spawning AAudio sink for Spotify Soloist");
    let child = match spawn_with_hash_mismatch_retry(
        allow_retry,
        || spawn_process(AAUDIO_SINK_BIN_PATH, &args, &env),
        |err| is_hash_mismatch_error(&err.to_string()),
        || {
            warn!("AAudio sink binary hash mismatch; re-syncing bundled binary and retrying once");
            let platform = get_platform()?;
            extract_aaudio_sink(&platform.arch)
        },
        || {
            warn!("AAudio sink binary hash mismatch persisted after refresh; removing cached binary");
            let _ = fs::remove_file(AAUDIO_SINK_BIN_PATH);
        },
    ) {
        Ok(child) => child,
        Err(err) => {
            if is_hash_mismatch_error(&err.to_string()) {
                *SOLOIST_PROVISION_STATE.lock().unwrap() = Some(Err(err.to_string()));
            }
            return Err(err);
        }
    };

    let runtime_for_exit = Arc::clone(runtime);
    let child_id = child.id;
    child.on_stderr(|data| {
        let text = String::from_utf8_lossy(data);
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                warn!("[aaudio_sink] {trimmed}");
            }
        }
    });
    child.on_exit(move |code| {
        warn!("AAudio sink exited with code {code}");
        let mut guard = runtime_for_exit.aaudio_process.lock().unwrap();
        if guard.as_ref().is_some_and(|p| p.id == child_id) {
            *guard = None;
        }
    });
    *sink_guard = Some(child);
    Ok(())
}

fn ensure_soloist_dirs() -> MoosyncResult<()> {
    fs::create_dir_all(SOLOIST_DATA_DIR)
        .map_err(|e| MoosyncError::String(format!("Failed to create soloist data dir: {e}")))?;
    fs::create_dir_all(SOLOIST_CACHE_DIR)
        .map_err(|e| MoosyncError::String(format!("Failed to create soloist cache dir: {e}")))
}

pub(super) fn spawn_soloist_daemon(
    runtime: &Arc<SoloistRuntime>,
    port: u16,
    api_key: &str,
    allow_retry_soloist: bool,
    allow_retry_aaudio: bool,
) -> MoosyncResult<()> {
    if let Err(err) = ensure_soloist_dirs() {
        runtime.daemon_failed.store(true, Ordering::SeqCst);
        return Err(err);
    }

    let is_android = get_platform()
        .map(|p| p.os == "android")
        .unwrap_or(false);
    let ws_arg = format!("127.0.0.1:{port}");
    let args = vec![
        "--device-name",
        SOLOIST_DEVICE_NAME,
        "--ws",
        &ws_arg,
        "--data-dir",
        SOLOIST_DATA_DIR,
        "--cache-dir",
        SOLOIST_CACHE_DIR,
        "--api-key",
        api_key,
    ];

    if is_android && let Err(err) = ensure_aaudio_sink_started(runtime, allow_retry_aaudio) {
        runtime.daemon_failed.store(true, Ordering::SeqCst);
        return Err(err);
    }

    let env = build_soloist_env(Some(api_key));
    if let Some(old_proc) = runtime.process.lock().unwrap().take() {
        warn!(
            "Killing previous Spotify Soloist process (id: {}) before spawning new instance",
            old_proc.id
        );
        let _ = old_proc.kill();
    }
    runtime.clear_connection_state();

    let (quality, clear_on_default) = {
        let session = runtime.session.lock().unwrap();
        (session.audio_quality, session.clear_quality_on_default)
    };
    if let Err(err) =
        apply_audio_quality_prefs(Path::new(SOLOIST_DATA_DIR), quality, clear_on_default)
    {
        warn!("Failed to apply Spotify Soloist audio quality preferences: {err}");
    }
    {
        let mut session = runtime.session.lock().unwrap();
        session.applied_audio_quality = Some(quality);
        session.clear_quality_on_default = false;
    }

    info!("Spawning Spotify Soloist on ws port {port}");
    let child = match spawn_soloist_process(&args, &env, allow_retry_soloist) {
        Ok(child) => child,
        Err(err) => {
            runtime.daemon_failed.store(true, Ordering::SeqCst);
            return Err(err);
        }
    };

    match child.get_status() {
        Ok((true, _)) => {}
        Ok((false, exit_code)) => {
            runtime.daemon_failed.store(true, Ordering::SeqCst);
            if exit_code == Some(EXPIRATION_EXIT_CODE) {
                cleanup_expired_binaries();
                return Err(MoosyncError::String(
                    "Spotify Soloist build expired (exit code 10).".into(),
                ));
            }
            let err_msg = format!("Spotify Soloist exited immediately (exit code: {exit_code:?})");
            runtime.set_status(SoloistStatus::Error(err_msg.clone()));
            return Err(MoosyncError::String(err_msg));
        }
        Err(err) => {
            runtime.daemon_failed.store(true, Ordering::SeqCst);
            let err_msg = format!("Spotify Soloist exited immediately ({err})");
            runtime.set_status(SoloistStatus::Error(err_msg.clone()));
            return Err(MoosyncError::String(err_msg));
        }
    }

    let ctx = Arc::new(DaemonContext {
        process_id: child.id,
        runtime: Arc::clone(runtime),
        connected: AtomicBool::new(false),
        bind_failed: AtomicBool::new(false),
        another_session_running: AtomicBool::new(false),
        last_error_line: Mutex::new(None),
    });

    let stderr_ctx = Arc::clone(&ctx);
    child.on_stderr(move |data| stderr_ctx.on_output(data));

    let stdout_ctx = Arc::clone(&ctx);
    child.on_stdout(move |data| stdout_ctx.on_output(data));

    let exit_ctx = Arc::clone(&ctx);
    child.on_exit(move |code| exit_ctx.on_exit(code));

    *runtime.process.lock().unwrap() = Some(child);
    runtime.daemon_started.store(true, Ordering::SeqCst);
    runtime.daemon_failed.store(false, Ordering::SeqCst);
    runtime.ws_ready.store(false, Ordering::SeqCst);

    if connect_socket_once(runtime, port).is_ok() {
        ctx.connected.store(true, Ordering::SeqCst);
        runtime
            .session_lock_conflict
            .store(false, Ordering::SeqCst);
        runtime.session.lock().unwrap().is_paired = true;
        runtime.set_status(SoloistStatus::Connected("Paired and ready".into()));
    } else {
        runtime.set_status(SoloistStatus::Connected("Waiting for Soloist...".into()));
    }

    Ok(())
}

pub(super) fn start_pairing_mode(
    runtime: &Arc<SoloistRuntime>,
    is_premium: bool,
    api_key: &str,
) -> MoosyncResult<()> {
    if !is_premium {
        return Err(MoosyncError::String(
            "Spotify Premium is required to pair Spotify Soloist".into(),
        ));
    }

    if runtime.is_paired() {
        runtime.set_status(SoloistStatus::Connected("Paired and ready".into()));
        return Ok(());
    }

    if api_key.is_empty() {
        runtime.pairing_failed.store(true, Ordering::SeqCst);
        runtime.set_status(SoloistStatus::Inactive(
            "Soloist API Key not configured".into(),
        ));
        return Err(MoosyncError::String(
            "Soloist API Key is required to pair Spotify Soloist".into(),
        ));
    }

    let mut pairing_guard = runtime.pairing_process.lock().unwrap();
    if let Some(proc) = pairing_guard.as_ref() {
        if proc.get_status().map(|(running, _)| running).unwrap_or(false) {
            runtime.set_status(SoloistStatus::Discovery(
                "Advertising 'Moosync' via Spotify Connect".into(),
            ));
            return Ok(());
        }
        *pairing_guard = None;
    }

    if let Some(Err(ref err)) = *SOLOIST_PROVISION_STATE.lock().unwrap() {
        runtime.pairing_failed.store(true, Ordering::SeqCst);
        runtime.set_status(SoloistStatus::Error(err.clone()));
        return Err(MoosyncError::String(err.clone()));
    }

    let freshly_downloaded = match ensure_binary_downloaded(is_premium) {
        Ok(downloaded) => downloaded,
        Err(err) => {
            runtime.pairing_failed.store(true, Ordering::SeqCst);
            runtime.set_status(SoloistStatus::Error(err.to_string()));
            return Err(err);
        }
    };

    if let Err(err) = ensure_soloist_dirs() {
        runtime.pairing_failed.store(true, Ordering::SeqCst);
        runtime.set_status(SoloistStatus::Error(err.to_string()));
        return Err(err);
    }

    let is_android = get_platform()
        .map(|p| p.os == "android")
        .unwrap_or(false);
    let mut args = vec![
        "--pair",
        "--device-name",
        SOLOIST_DEVICE_NAME,
        "--data-dir",
        SOLOIST_DATA_DIR,
    ];
    if is_android {
        args.push("--cache-dir");
        args.push(SOLOIST_CACHE_DIR);
    }
    if !api_key.is_empty() {
        args.push("--api-key");
        args.push(api_key);
    }

    let env = build_soloist_env(None);
    info!("Spawning Spotify Soloist in pairing mode");
    let child = match spawn_soloist_process(&args, &env, !freshly_downloaded) {
        Ok(child) => child,
        Err(err) => {
            runtime.pairing_failed.store(true, Ordering::SeqCst);
            runtime.set_status(SoloistStatus::Error(err.to_string()));
            return Err(err);
        }
    };

    let last_output: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let stdout_last = Arc::clone(&last_output);
    child.on_stdout(move |data| {
        let text = String::from_utf8_lossy(data);
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                info!("[soloist pairing stdout] {trimmed}");
                *stdout_last.lock().unwrap() = Some(trimmed.to_string());
            }
        }
    });
    let stderr_last = Arc::clone(&last_output);
    child.on_stderr(move |data| {
        let text = String::from_utf8_lossy(data);
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                warn!("[soloist pairing stderr] {trimmed}");
                *stderr_last.lock().unwrap() = Some(trimmed.to_string());
            }
        }
    });
    let child_id = child.id;
    let runtime_for_exit = Arc::clone(runtime);
    let api_key_for_exit = api_key.to_string();
    child.on_exit(move |code| {
        {
            let mut guard = runtime_for_exit.pairing_process.lock().unwrap();
            if guard.as_ref().is_some_and(|p| p.id == child_id) {
                *guard = None;
            }
        }
        if code == EXPIRATION_EXIT_CODE {
            cleanup_expired_binaries();
            runtime_for_exit
                .pairing_failed
                .store(true, Ordering::SeqCst);
            runtime_for_exit.daemon_failed.store(true, Ordering::SeqCst);
            runtime_for_exit.set_status(SoloistStatus::Error(
                "Spotify Soloist build expired (exit code 10).".into(),
            ));
            return;
        }
        if code == 0 || SoloistRuntime::has_stored_session() {
            runtime_for_exit.session.lock().unwrap().is_paired = true;
            runtime_for_exit
                .pairing_failed
                .store(false, Ordering::SeqCst);
            if !api_key_for_exit.is_empty() {
                if let Err(err) = start_soloist(&runtime_for_exit, is_premium, &api_key_for_exit) {
                    warn!("Failed to start Spotify Soloist after pairing: {err}");
                    runtime_for_exit.set_status(SoloistStatus::Error(err.to_string()));
                }
                return;
            }
            runtime_for_exit.set_status(SoloistStatus::Connected("Paired and ready".into()));
            return;
        }
        runtime_for_exit
            .pairing_failed
            .store(true, Ordering::SeqCst);
        let detail = last_output
            .lock()
            .unwrap()
            .as_ref()
            .map(|msg| format!(" ({msg})"))
            .unwrap_or_default();
        runtime_for_exit.set_status(SoloistStatus::Error(format!(
            "Pairing exited with code {code}{detail}"
        )));
    });

    match child.get_status() {
        Ok((true, _)) => {}
        Ok((false, exit_code)) => {
            runtime.pairing_failed.store(true, Ordering::SeqCst);
            if exit_code == Some(EXPIRATION_EXIT_CODE) {
                cleanup_expired_binaries();
                runtime.daemon_failed.store(true, Ordering::SeqCst);
                let err_msg = "Spotify Soloist build expired (exit code 10).".to_string();
                runtime.set_status(SoloistStatus::Error(err_msg.clone()));
                return Err(MoosyncError::String(err_msg));
            }
            let err_msg = format!("Pairing exited immediately with code {exit_code:?}");
            runtime.set_status(SoloistStatus::Error(err_msg.clone()));
            return Err(MoosyncError::String(err_msg));
        }
        Err(err) => {
            if runtime.is_paired() {
                return Ok(());
            }
            runtime.pairing_failed.store(true, Ordering::SeqCst);
            let err_msg = format!("Pairing exited immediately ({err})");
            runtime.set_status(SoloistStatus::Error(err_msg.clone()));
            return Err(MoosyncError::String(err_msg));
        }
    }

    *pairing_guard = Some(child);
    runtime.pairing_failed.store(false, Ordering::SeqCst);
    runtime.set_status(SoloistStatus::Discovery(
        "Advertising 'Moosync' via Spotify Connect".into(),
    ));
    Ok(())
}

pub(super) fn poll_pairing_status(runtime: &Arc<SoloistRuntime>) -> MoosyncResult<bool> {
    if runtime.is_paired() {
        runtime.set_status(SoloistStatus::Connected("Paired and ready".into()));
        return Ok(true);
    }

    let mut pairing_guard = runtime.pairing_process.lock().unwrap();
    let Some(proc) = pairing_guard.as_ref() else {
        return Ok(false);
    };
    let exit_code = match proc.get_status() {
        Ok((true, _)) => {
            runtime.set_status(SoloistStatus::Discovery(
                "Advertising 'Moosync' via Spotify Connect".into(),
            ));
            return Ok(false);
        }
        Ok((false, exit_code)) => exit_code,
        Err(_) => {
            *pairing_guard = None;
            drop(pairing_guard);
            if runtime.is_paired() {
                runtime.set_status(SoloistStatus::Connected("Paired and ready".into()));
                return Ok(true);
            }
            runtime.pairing_failed.store(true, Ordering::SeqCst);
            let still_discovering = matches!(
                runtime.session.lock().unwrap().status,
                SoloistStatus::Discovery(_)
            );
            if still_discovering {
                runtime.set_status(SoloistStatus::Error("Pairing process exited".into()));
            }
            return Ok(false);
        }
    };

    *pairing_guard = None;
    if exit_code == Some(0) {
        info!("Soloist pairing completed successfully");
        runtime.session.lock().unwrap().is_paired = true;
        runtime.pairing_failed.store(false, Ordering::SeqCst);
        runtime.set_status(SoloistStatus::Connected("Paired and ready".into()));
        return Ok(true);
    }
    if exit_code == Some(EXPIRATION_EXIT_CODE) {
        cleanup_expired_binaries();
        runtime.pairing_failed.store(true, Ordering::SeqCst);
        runtime.daemon_failed.store(true, Ordering::SeqCst);
        let msg = "Spotify Soloist build expired (exit code 10).".to_string();
        runtime.set_status(SoloistStatus::Error(msg.clone()));
        return Err(MoosyncError::String(msg));
    }

    warn!("Soloist pairing process exited with code: {exit_code:?}");
    runtime.pairing_failed.store(true, Ordering::SeqCst);
    runtime.set_status(SoloistStatus::Error(format!(
        "Pairing exited with code {exit_code:?}"
    )));
    Ok(false)
}

pub(super) fn start_soloist(
    runtime: &Arc<SoloistRuntime>,
    is_premium: bool,
    api_key: &str,
) -> MoosyncResult<bool> {
    if !is_premium {
        return Err(MoosyncError::String(
            "Spotify Premium is required for Spotify Soloist".into(),
        ));
    }
    if api_key.is_empty() {
        runtime.daemon_failed.store(true, Ordering::SeqCst);
        runtime.set_status(SoloistStatus::Inactive(
            "Soloist API Key not configured".into(),
        ));
        return Err(MoosyncError::String(
            "Soloist API Key is required for Spotify Soloist".into(),
        ));
    }

    if let Some(Err(ref err)) = *SOLOIST_PROVISION_STATE.lock().unwrap() {
        runtime.daemon_failed.store(true, Ordering::SeqCst);
        runtime.set_status(SoloistStatus::Error(err.clone()));
        return Err(MoosyncError::String(err.clone()));
    }

    if runtime.session_lock_conflict.load(Ordering::SeqCst) {
        return Err(MoosyncError::String(
            "Another Spotify Soloist session is already running for this data directory".into(),
        ));
    }

    runtime.last_is_premium.store(is_premium, Ordering::SeqCst);
    runtime.session.lock().unwrap().last_api_key = api_key.to_string();

    let mut freshly_downloaded = match ensure_binary_downloaded(is_premium) {
        Ok(downloaded) => downloaded,
        Err(err) => {
            runtime.daemon_failed.store(true, Ordering::SeqCst);
            return Err(err);
        }
    };

    if let Some(pairing_proc) = runtime.pairing_process.lock().unwrap().take() {
        let _ = pairing_proc.kill();
    }

    let existing_running = {
        let mut proc_guard = runtime.process.lock().unwrap();
        if let Some(proc) = proc_guard.as_ref() {
            let (running, exit_code) = proc.get_status().unwrap_or((false, None));
            if running {
                true
            } else {
                let _ = proc_guard.take();
                runtime.clear_connection_state();
                if exit_code == Some(EXPIRATION_EXIT_CODE) {
                    cleanup_expired_binaries();
                    drop(proc_guard);
                    freshly_downloaded = match ensure_binary_downloaded(is_premium) {
                        Ok(downloaded) => downloaded,
                        Err(err) => {
                            runtime.daemon_failed.store(true, Ordering::SeqCst);
                            return Err(err);
                        }
                    };
                }
                false
            }
        } else {
            false
        }
    };

    let needs_restart = runtime.pending_restart.swap(false, Ordering::SeqCst);
    if existing_running && !needs_restart {
        if runtime.ws.lock().unwrap().is_some() {
            return Ok(false);
        }
        if runtime.ws_ready.load(Ordering::SeqCst) {
            let port = runtime.port();
            if connect_socket_once(runtime, port).is_ok() {
                runtime.restart_attempts.store(0, Ordering::SeqCst);
                runtime.set_status(SoloistStatus::Connected("Paired and ready".into()));
                return Ok(!runtime.awaiting_auth.load(Ordering::SeqCst)
                    && runtime.pending_play.swap(false, Ordering::SeqCst));
            }
        }
        return Ok(false);
    }

    runtime.restart_attempts.store(0, Ordering::SeqCst);
    let port = runtime.port();
    spawn_soloist_daemon(runtime, port, api_key, !freshly_downloaded, false)?;
    Ok(false)
}

pub(super) fn restart_or_queue_for_quality_change(
    runtime: &Arc<SoloistRuntime>,
    is_premium: bool,
    api_key: &str,
) -> MoosyncResult<()> {
    let (quality, applied, clear_on_default) = {
        let session = runtime.session.lock().unwrap();
        (
            session.audio_quality,
            session.applied_audio_quality,
            session.clear_quality_on_default,
        )
    };

    if !runtime.is_own_process_running() {
        runtime.pending_restart.store(false, Ordering::SeqCst);
        match apply_audio_quality_prefs(Path::new(SOLOIST_DATA_DIR), quality, clear_on_default) {
            Ok(_) if clear_on_default => {
                runtime.session.lock().unwrap().clear_quality_on_default = false;
            }
            Ok(_) => {}
            Err(err) => {
                warn!("Failed to apply Spotify Soloist audio quality preferences: {err}");
            }
        }
        return Ok(());
    }

    if applied == Some(quality) && !clear_on_default {
        runtime.pending_restart.store(false, Ordering::SeqCst);
        return Ok(());
    }

    if runtime.is_playing() {
        runtime.pending_restart.store(true, Ordering::SeqCst);
        info!("Spotify Soloist is playing; queued restart for audio quality change");
        return Ok(());
    }

    runtime.pending_restart.store(false, Ordering::SeqCst);
    if !is_premium || api_key.is_empty() || runtime.session_lock_conflict.load(Ordering::SeqCst) {
        return Ok(());
    }

    runtime.last_is_premium.store(is_premium, Ordering::SeqCst);
    runtime.session.lock().unwrap().last_api_key = api_key.to_string();
    runtime.restart_attempts.store(0, Ordering::SeqCst);
    spawn_soloist_daemon(runtime, runtime.port(), api_key, false, false)
}

pub(super) fn restart_soloist_if_pending(runtime: &Arc<SoloistRuntime>) -> MoosyncResult<()> {
    if !runtime.pending_restart.swap(false, Ordering::SeqCst) {
        return Ok(());
    }
    if !runtime.is_own_process_running() {
        return Ok(());
    }
    let is_premium = runtime.last_is_premium.load(Ordering::SeqCst);
    let api_key = runtime.session.lock().unwrap().last_api_key.clone();
    if !is_premium || api_key.is_empty() || runtime.session_lock_conflict.load(Ordering::SeqCst) {
        return Ok(());
    }
    runtime.restart_attempts.store(0, Ordering::SeqCst);
    spawn_soloist_daemon(runtime, runtime.port(), &api_key, false, false)
}

pub(super) fn recover_soloist(runtime: &Arc<SoloistRuntime>) -> MoosyncResult<bool> {
    let is_premium = runtime.last_is_premium.load(Ordering::SeqCst);
    let api_key = runtime.session.lock().unwrap().last_api_key.clone();
    if !is_premium || api_key.is_empty() {
        return Err(MoosyncError::String(
            "Soloist WebSocket not connected".into(),
        ));
    }
    start_soloist(runtime, is_premium, &api_key)
}
