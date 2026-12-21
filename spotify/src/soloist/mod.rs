pub mod elf_align;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

use futures::executor::block_on;
use moosync_edk::{
    api::{
        duration_to_proto, get_platform, notify_player_event, register_user_preference,
        spawn_process,
    },
    info,
    types::{
        player_event, preference_value, ChildProcess, Duration as ProtoDuration, LoadingEvent,
        NotifyPlayerEventRequest, PlayerEvent, PreferenceItem, PreferenceType, PreferenceValue,
        RegisterUserPreferenceRequest, Song, StatusDot, StatusDotColor, StatusDotList,
        WebSocketClient, WebSocketMessage,
    },
    warn, MoosyncError, MoosyncResult,
};

mod binary_paths;
mod client;
mod downloader;
mod parser;
mod state;

pub use binary_paths::{
    LEGACY_SOLOIST_ANDROID_X86_64_BIN_PATH, SOLOIST_ALIGNED_BIN_PATH, SOLOIST_BIN_DIR,
    SOLOIST_BIN_PATH,
};
use crate::guidance::is_hash_mismatch_error;
use binary_paths::{
    build_soloist_tag, cleanup_all_soloist_binaries, finalize_android_soloist_binary,
    find_soloist_binary, parse_changelog_version, parse_http_date_ymd, soloist_binary_filename,
    spawn_with_hash_mismatch_retry, sync_bundled_binary,
};
pub use client::{SoloistPosition, SoloistWsCommand, SoloistWsEvent, SoloistWsResponse};
pub use downloader::{
    align_elf_16k_if_needed, extract_soloist_binary, extract_soloist_changelog,
    get_soloist_download_url,
};
pub use parser::{
    DEFAULT_WS_PORT, is_bind_failure, is_error_line, next_candidate_port, parse_listening_port,
};
use state::{SoloistAction, SoloistPlaybackState, uri_to_song_id};

pub const AAUDIO_SINK_BIN_PATH: &str = "/cache/bin/aaudio_sink";
pub const SOLOIST_GLIBC_DIR: &str = "/cache/glibc";
pub const PW_ANDROID_SOCK_PATH: &str = "@moosync_pw_aaudio";
pub const SOLOIST_DATA_DIR: &str = "/cache/soloist_data";
pub const SOLOIST_CACHE_DIR: &str = "/cache/soloist_data/cache";
pub const SOLOIST_DEVICE_NAME: &str = "Moosync";
pub const EXPIRATION_EXIT_CODE: i32 = 10;
const MAX_RESTART_ATTEMPTS: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoloistStatus {
    Inactive(String),
    Discovery(String),
    Connected(String),
    Error(String),
}

#[derive(Clone)]
struct SoloistConnectContext {
    process_id: usize,
    process: Arc<Mutex<Option<ChildProcess>>>,
    ws: Arc<Mutex<Option<WebSocketClient>>>,
    is_active: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    ws_ready: Arc<AtomicBool>,
    bind_failed: Arc<AtomicBool>,
    pending_uri: Arc<Mutex<Option<String>>>,
    pending_song_id: Arc<Mutex<Option<String>>>,
    pending_play: Arc<AtomicBool>,
    status: Arc<Mutex<SoloistStatus>>,
    is_paired: Arc<Mutex<bool>>,
    port: Arc<Mutex<u16>>,
    restart_attempts: Arc<AtomicU32>,
    last_api_key: Arc<Mutex<String>>,
    last_is_premium: Arc<AtomicBool>,
    aaudio_process: Arc<Mutex<Option<ChildProcess>>>,
    last_error_line: Arc<Mutex<Option<String>>>,
    playback_state: Arc<Mutex<SoloistPlaybackState>>,
}

impl SoloistConnectContext {
    fn is_current_process(&self) -> bool {
        let guard = self.process.lock().unwrap();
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
                warn!("[soloist] bind failure detected: {}", trimmed);
                self.bind_failed.store(true, Ordering::SeqCst);
                *self.last_error_line.lock().unwrap() = Some(trimmed.to_string());
                // Drop any WebSocket that may have accidentally connected to another instance on this port
                *self.ws.lock().unwrap() = None;
                self.is_active.store(false, Ordering::SeqCst);
                self.connected.store(false, Ordering::SeqCst);
                continue;
            }

            if let Some(parsed_port) = parse_listening_port(trimmed) {
                info!("[soloist] {}", trimmed);
                *self.port.lock().unwrap() = parsed_port;

                let current_port_connected = self.connected.load(Ordering::SeqCst);
                if (!current_port_connected || self.ws.lock().unwrap().is_none())
                    && connect_socket_once(
                        &self.ws,
                        &self.is_active,
                        &self.playback_state,
                        parsed_port,
                    )
                    .is_ok()
                {
                    self.ws_ready.store(true, Ordering::SeqCst);
                    self.connected.store(true, Ordering::SeqCst);
                    self.restart_attempts.store(0, Ordering::SeqCst);
                    *self.is_paired.lock().unwrap() = true;
                    let status = SoloistStatus::Connected("Paired and ready".into());
                    *self.status.lock().unwrap() = status.clone();
                    push_status_preference(&status);
                    self.flush_pending_play();
                } else if self.ws.lock().unwrap().is_some() {
                    self.ws_ready.store(true, Ordering::SeqCst);
                    self.flush_pending_play();
                }
                continue;
            }

            if is_error_line(trimmed) {
                warn!("[soloist] {}", trimmed);
                *self.last_error_line.lock().unwrap() = Some(trimmed.to_string());
            } else {
                info!("[soloist] {}", trimmed);
            }
        }
    }

    fn flush_pending_play(&self) {
        if !self.pending_play.swap(false, Ordering::SeqCst) {
            return;
        }
        if !self.is_active.load(Ordering::SeqCst) {
            if send_ws_command(&self.ws, &SoloistWsCommand::new("activate")).is_ok() {
                self.is_active.store(true, Ordering::SeqCst);
            }
        }
        let uri = self.pending_uri.lock().unwrap().take();
        let song_id = self.pending_song_id.lock().unwrap().take();
        self.playback_state
            .lock()
            .unwrap()
            .on_play(uri.as_deref(), song_id.as_deref());
        if send_ws_command(
            &self.ws,
            &SoloistWsCommand {
                uri: uri.as_deref(),
                ..SoloistWsCommand::new("play")
            },
        )
        .is_ok()
        {
            emit_player_event(player_event::Event::Play(true));
        }
    }

    fn on_exit(&self, code: i32) {
        if !self.is_current_process() {
            return;
        }
        *self.process.lock().unwrap() = None;
        *self.ws.lock().unwrap() = None;
        self.is_active.store(false, Ordering::SeqCst);
        self.connected.store(false, Ordering::SeqCst);
        self.ws_ready.store(false, Ordering::SeqCst);

        if code == EXPIRATION_EXIT_CODE {
            handle_expiration_cleanup();
        }

        let attempts = self.restart_attempts.fetch_add(1, Ordering::SeqCst);
        let is_premium = self.last_is_premium.load(Ordering::SeqCst);
        let api_key = self.last_api_key.lock().unwrap().clone();
        if attempts < MAX_RESTART_ATTEMPTS && is_premium && !api_key.is_empty() {
            let bind_failed = self.bind_failed.swap(false, Ordering::SeqCst);
            if bind_failed || code != 0 {
                let mut port_guard = self.port.lock().unwrap();
                *port_guard = next_candidate_port(*port_guard);
                warn!(
                    "Soloist exited (code: {}); auto-restarting on port {} (attempt {}/{})",
                    code,
                    *port_guard,
                    attempts + 1,
                    MAX_RESTART_ATTEMPTS
                );
            }
            let port = *self.port.lock().unwrap();
            let state = SharedSoloistState {
                process: Arc::clone(&self.process),
                aaudio_process: Arc::clone(&self.aaudio_process),
                ws: Arc::clone(&self.ws),
                port: Arc::clone(&self.port),
                is_paired: Arc::clone(&self.is_paired),
                is_active: Arc::clone(&self.is_active),
                ws_ready: Arc::clone(&self.ws_ready),
                status: Arc::clone(&self.status),
                pending_uri: Arc::clone(&self.pending_uri),
                pending_song_id: Arc::clone(&self.pending_song_id),
                pending_play: Arc::clone(&self.pending_play),
                restart_attempts: Arc::clone(&self.restart_attempts),
                last_api_key: Arc::clone(&self.last_api_key),
                last_is_premium: Arc::clone(&self.last_is_premium),
                playback_state: Arc::clone(&self.playback_state),
            };
            if let Err(err) = spawn_soloist_daemon(&state, port, &api_key, true, true) {
                let status = SoloistStatus::Error(format!(
                    "Spotify Soloist exited (code: {}) and restart failed: {}",
                    code, err
                ));
                *self.status.lock().unwrap() = status.clone();
                push_status_preference(&status);
            }
            return;
        }

        let detail = self
            .last_error_line
            .lock()
            .unwrap()
            .as_ref()
            .map(|msg| format!(": {}", msg))
            .unwrap_or_default();
        let status = SoloistStatus::Error(format!(
            "Spotify Soloist exited (code: {}){}",
            code, detail
        ));
        *self.status.lock().unwrap() = status.clone();
        push_status_preference(&status);
    }
}

#[derive(Clone)]
struct SharedSoloistState {
    process: Arc<Mutex<Option<ChildProcess>>>,
    aaudio_process: Arc<Mutex<Option<ChildProcess>>>,
    ws: Arc<Mutex<Option<WebSocketClient>>>,
    port: Arc<Mutex<u16>>,
    is_paired: Arc<Mutex<bool>>,
    is_active: Arc<AtomicBool>,
    ws_ready: Arc<AtomicBool>,
    status: Arc<Mutex<SoloistStatus>>,
    pending_uri: Arc<Mutex<Option<String>>>,
    pending_song_id: Arc<Mutex<Option<String>>>,
    pending_play: Arc<AtomicBool>,
    restart_attempts: Arc<AtomicU32>,
    last_api_key: Arc<Mutex<String>>,
    last_is_premium: Arc<AtomicBool>,
    playback_state: Arc<Mutex<SoloistPlaybackState>>,
}

fn build_status_preference_item(status: &SoloistStatus) -> PreferenceItem {
    let (title, subtitle, color) = match status {
        SoloistStatus::Inactive(msg) => ("Inactive", msg.clone(), StatusDotColor::Off),
        SoloistStatus::Discovery(msg) => ("Discovery", msg.clone(), StatusDotColor::Warn),
        SoloistStatus::Connected(msg) => ("Connected", msg.clone(), StatusDotColor::Info),
        SoloistStatus::Error(msg) => ("Error", msg.clone(), StatusDotColor::Error),
    };
    PreferenceItem {
        id: "soloist_status".into(),
        pref_type: PreferenceType::StatusGroup as i32,
        title: "Soloist Status".into(),
        subtitle: "Current state of the Spotify Soloist playback daemon".into(),
        value: Some(PreferenceValue {
            value: Some(preference_value::Value::StatusList(StatusDotList {
                values: vec![StatusDot {
                    title: title.into(),
                    subtitle,
                    color: color as i32,
                }],
            })),
        }),
        ..Default::default()
    }
}

fn push_status_preference(status: &SoloistStatus) {
    let _ = register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![build_status_preference_item(status)],
    });
}

pub struct SoloistPlayer {
    pairing_process: Mutex<Option<ChildProcess>>,
    process: Arc<Mutex<Option<ChildProcess>>>,
    aaudio_process: Arc<Mutex<Option<ChildProcess>>>,
    ws: Arc<Mutex<Option<WebSocketClient>>>,
    port: Arc<Mutex<u16>>,
    is_paired: Arc<Mutex<bool>>,
    is_active: Arc<AtomicBool>,
    ws_ready: Arc<AtomicBool>,
    gapless_enabled: AtomicBool,
    status: Arc<Mutex<SoloistStatus>>,
    pending_uri: Arc<Mutex<Option<String>>>,
    pending_song_id: Arc<Mutex<Option<String>>>,
    pending_play: Arc<AtomicBool>,
    restart_attempts: Arc<AtomicU32>,
    last_api_key: Arc<Mutex<String>>,
    last_is_premium: Arc<AtomicBool>,
    playback_state: Arc<Mutex<SoloistPlaybackState>>,
}

impl SoloistPlayer {
    pub fn new() -> Self {
        let is_paired = Self::has_stored_session();
        let initial_status = if is_paired {
            SoloistStatus::Connected("Paired and ready".into())
        } else {
            SoloistStatus::Inactive("Not running".into())
        };
        Self {
            pairing_process: Mutex::new(None),
            process: Arc::new(Mutex::new(None)),
            aaudio_process: Arc::new(Mutex::new(None)),
            ws: Arc::new(Mutex::new(None)),
            port: Arc::new(Mutex::new(DEFAULT_WS_PORT)),
            is_paired: Arc::new(Mutex::new(is_paired)),
            is_active: Arc::new(AtomicBool::new(false)),
            ws_ready: Arc::new(AtomicBool::new(false)),
            gapless_enabled: AtomicBool::new(true),
            status: Arc::new(Mutex::new(initial_status)),
            pending_uri: Arc::new(Mutex::new(None)),
            pending_song_id: Arc::new(Mutex::new(None)),
            pending_play: Arc::new(AtomicBool::new(false)),
            restart_attempts: Arc::new(AtomicU32::new(0)),
            last_api_key: Arc::new(Mutex::new(String::new())),
            last_is_premium: Arc::new(AtomicBool::new(false)),
            playback_state: Arc::new(Mutex::new(SoloistPlaybackState::new())),
        }
    }

    fn shared_state(&self) -> SharedSoloistState {
        SharedSoloistState {
            process: Arc::clone(&self.process),
            aaudio_process: Arc::clone(&self.aaudio_process),
            ws: Arc::clone(&self.ws),
            port: Arc::clone(&self.port),
            is_paired: Arc::clone(&self.is_paired),
            is_active: Arc::clone(&self.is_active),
            ws_ready: Arc::clone(&self.ws_ready),
            status: Arc::clone(&self.status),
            pending_uri: Arc::clone(&self.pending_uri),
            pending_song_id: Arc::clone(&self.pending_song_id),
            pending_play: Arc::clone(&self.pending_play),
            restart_attempts: Arc::clone(&self.restart_attempts),
            last_api_key: Arc::clone(&self.last_api_key),
            last_is_premium: Arc::clone(&self.last_is_premium),
            playback_state: Arc::clone(&self.playback_state),
        }
    }

    pub fn set_status(&self, status: SoloistStatus) {
        *self.status.lock().unwrap() = status.clone();
        push_status_preference(&status);
    }

    pub fn status_preference_item(&self) -> PreferenceItem {
        let mut status = self.status.lock().unwrap().clone();
        if matches!(status, SoloistStatus::Discovery(_)) {
            if let Ok(mut pairing_guard) = self.pairing_process.try_lock() {
                if let Some(proc) = pairing_guard.as_ref() {
                    if let Ok((false, exit_code)) = proc.get_status() {
                        *pairing_guard = None;
                        status = if Self::has_stored_session() {
                            SoloistStatus::Connected("Paired and ready".into())
                        } else {
                            SoloistStatus::Error(format!("Pairing exited with code {:?}", exit_code))
                        };
                        *self.status.lock().unwrap() = status.clone();
                    }
                }
            }
        } else if matches!(status, SoloistStatus::Connected(_)) {
            if let Ok(mut process_guard) = self.process.try_lock() {
                if let Some(proc) = process_guard.as_ref() {
                    if let Ok((false, exit_code)) = proc.get_status() {
                        *process_guard = None;
                        status = SoloistStatus::Error(format!(
                            "Spotify Soloist exited (code: {:?})",
                            exit_code
                        ));
                        *self.status.lock().unwrap() = status.clone();
                    }
                }
            }
        }
        build_status_preference_item(&status)
    }

    pub fn is_paired(&self) -> bool {
        let mut paired = self.is_paired.lock().unwrap();
        if !*paired && Self::has_stored_session() {
            *paired = true;
        }
        *paired
    }

    fn has_stored_session() -> bool {
        for users_dir in [
            Path::new(SOLOIST_DATA_DIR).join("settings").join("Users"),
            Path::new(SOLOIST_CACHE_DIR).join("Users"),
        ] {
            if let Ok(user_entries) = fs::read_dir(&users_dir)
                && user_entries
                    .flatten()
                    .any(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
            {
                return true;
            }
        }

        let Ok(entries) = fs::read_dir(SOLOIST_DATA_DIR) else {
            return false;
        };
        entries.flatten().any(|entry| {
            if !entry.path().is_file() {
                return false;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            !name_str.starts_with('.')
                && !name_str.ends_with(".pid")
                && !name_str.ends_with(".addr")
                && !name_str.ends_with(".port")
        })
    }

    pub fn set_port(&self, port: u16) {
        let mut p = self.port.lock().unwrap();
        *p = port;
    }

    pub fn get_port(&self) -> u16 {
        *self.port.lock().unwrap()
    }

    fn soloist_bin_path() -> String {
        let is_android = get_platform()
            .map(|platform| platform.os == "android")
            .unwrap_or(false);
        find_soloist_binary(Path::new(SOLOIST_BIN_DIR), is_android)
            .map(|path| path.to_string_lossy().to_string())
            .unwrap_or_else(|| SOLOIST_BIN_PATH.to_string())
    }

    fn bundled_glibc_path(arch: &str) -> Option<&'static str> {
        match arch {
            "x86_64" => Some("/ext/glibc_x86_64.tar.gz"),
            "aarch64" => Some("/ext/glibc_arm64.tar.gz"),
            _ => None,
        }
    }

    fn bundled_aaudio_sink_path(arch: &str) -> Option<&'static str> {
        match arch {
            "x86_64" | "aarch64" => Some("/ext/aaudio_sink"),
            _ => None,
        }
    }

    fn extract_glibc_archive(arch: &str) -> MoosyncResult<()> {
        let glibc_dir = Path::new(SOLOIST_GLIBC_DIR);
        if glibc_dir.join("libpipewire-0.3.so.0").exists() && glibc_dir.join("libc.so.6").exists() {
            return Ok(());
        }
        let archive_path = Self::bundled_glibc_path(arch).ok_or_else(|| {
            MoosyncError::String(format!("Bundled glibc not yet available for arch: {}", arch))
        })?;
        let archive_file = fs::File::open(archive_path).map_err(|e| {
            MoosyncError::String(format!(
                "Failed to open bundled glibc {}: {}",
                archive_path, e
            ))
        })?;
        fs::create_dir_all(glibc_dir).map_err(|e| {
            MoosyncError::String(format!("Failed to create glibc directory: {}", e))
        })?;
        let gz = flate2::read::GzDecoder::new(archive_file);
        let mut archive = tar::Archive::new(gz);
        let entries = archive.entries().map_err(|e| {
            MoosyncError::String(format!("Failed to read bundled glibc entries: {}", e))
        })?;
        for entry_res in entries {
            let mut entry = entry_res.map_err(|e| {
                MoosyncError::String(format!("Failed to read bundled glibc entry: {}", e))
            })?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let entry_path = entry.path().map_err(|e| {
                MoosyncError::String(format!("Failed to read bundled glibc entry path: {}", e))
            })?;
            let Some(file_name) = entry_path.file_name() else {
                continue;
            };
            let dest = glibc_dir.join(file_name);
            let mut out_file = fs::File::create(&dest).map_err(|e| {
                MoosyncError::String(format!("Failed to create {}: {}", dest.display(), e))
            })?;
            std::io::copy(&mut entry, &mut out_file).map_err(|e| {
                MoosyncError::String(format!("Failed to write {}: {}", dest.display(), e))
            })?;
        }
        Ok(())
    }

    fn extract_aaudio_sink(arch: &str) -> MoosyncResult<()> {
        let sink_path = Path::new(AAUDIO_SINK_BIN_PATH);
        let Some(bundled_path) = Self::bundled_aaudio_sink_path(arch) else {
            return Ok(());
        };
        sync_bundled_binary(Path::new(bundled_path), sink_path).map_err(|e| {
            MoosyncError::String(format!("Failed to sync aaudio_sink binary: {}", e))
        })?;
        Ok(())
    }

    pub fn ensure_glibc_extracted(&self, arch: &str) -> MoosyncResult<()> {
        Self::extract_glibc_archive(arch)?;
        Self::extract_aaudio_sink(arch)
    }

    fn download_soloist_binary() -> MoosyncResult<()> {
        let platform = get_platform()?;
        let is_android = platform.os == "android";
        let bin_dir = Path::new(SOLOIST_BIN_DIR);

        info!("Downloading Spotify Soloist binary");
        let target_url = get_soloist_download_url(&platform.os, &platform.arch)?;

        let (bytes, last_modified) = block_on(async {
            let resp = reqwest::Client::new()
                .get(&target_url)
                .send()
                .await
                .map_err(|e| {
                    MoosyncError::String(format!("Failed to fetch soloist binary: {}", e))
                })?;
            if !resp.status().is_success() {
                return Err(MoosyncError::String(format!(
                    "Failed to fetch soloist binary: HTTP {}",
                    resp.status()
                )));
            }
            let last_modified = resp
                .headers()
                .get("last-modified")
                .and_then(|val| val.to_str().ok())
                .map(str::to_string);
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| MoosyncError::String(format!("Failed to read soloist bytes: {}", e)))?;
            Ok((bytes, last_modified))
        })?;

        fs::create_dir_all(bin_dir).map_err(|e| {
            MoosyncError::String(format!("Failed to create bin directory: {}", e))
        })?;

        let is_zip = target_url.ends_with(".zip");
        let version = extract_soloist_changelog(&bytes, is_zip)
            .and_then(|changelog| parse_changelog_version(&changelog));
        let build_date = last_modified.as_deref().and_then(parse_http_date_ymd);
        let tag = build_soloist_tag(version.as_deref(), build_date.as_deref());
        let bin_path = bin_dir.join(soloist_binary_filename(false, tag.as_deref()));
        let aligned_path = bin_dir.join(soloist_binary_filename(true, tag.as_deref()));

        cleanup_all_soloist_binaries(bin_dir);
        extract_soloist_binary(&bytes, is_zip, &bin_path)?;
        if is_android {
            finalize_android_soloist_binary(
                &bin_path,
                &aligned_path,
                Path::new(LEGACY_SOLOIST_ANDROID_X86_64_BIN_PATH),
                align_elf_16k_if_needed,
            )
            .map_err(|e| {
                MoosyncError::String(format!("Failed to finalize Android soloist binary: {}", e))
            })?;
        }

        info!(
            "Spotify Soloist binary downloaded successfully (tag: {})",
            tag.as_deref().unwrap_or("unversioned")
        );
        Ok(())
    }

    fn refresh_soloist_binary() -> MoosyncResult<()> {
        handle_expiration_cleanup();
        Self::download_soloist_binary()
    }

    pub fn ensure_binary_downloaded(&self, is_premium: bool) -> MoosyncResult<bool> {
        if !is_premium {
            return Err(MoosyncError::String(
                "Spotify Premium is required to download and use Spotify Soloist".into(),
            ));
        }

        let platform = get_platform()?;
        let is_android = platform.os == "android";
        if is_android {
            self.ensure_glibc_extracted(&platform.arch)?;
        }
        if find_soloist_binary(Path::new(SOLOIST_BIN_DIR), is_android).is_some() {
            return Ok(false);
        }

        Self::download_soloist_binary().map(|()| true)
    }

    fn build_soloist_env(api_key: Option<&str>) -> MoosyncResult<HashMap<String, String>> {
        let mut env = HashMap::new();
        if let Some(key) = api_key {
            env.insert("SPOTIFY_SOLOIST_API_KEY".to_string(), key.to_string());
        }
        if let Ok(platform) = get_platform() {
            if platform.os == "android" {
                env.insert("LD_LIBRARY_PATH".to_string(), SOLOIST_GLIBC_DIR.to_string());
                env.insert(
                    "LD_PRELOAD".to_string(),
                    "/cache/glibc/libpipewire-0.3.so.0".to_string(),
                );
                env.insert(
                    "GLIBC_TUNABLES".to_string(),
                    "glibc.pthread.rseq=0".to_string(),
                );
                env.insert(
                    "PW_ANDROID_SOCK_PATH".to_string(),
                    PW_ANDROID_SOCK_PATH.to_string(),
                );
                env.insert(
                    "SSL_CERT_DIR".to_string(),
                    "/system/etc/security/cacerts".to_string(),
                );
            }
        }
        Ok(env)
    }

    pub fn start_pairing_mode(&self, is_premium: bool, api_key: &str) -> MoosyncResult<()> {
        if !is_premium {
            return Err(MoosyncError::String(
                "Spotify Premium is required to pair Spotify Soloist".into(),
            ));
        }

        if self.is_paired() {
            self.set_status(SoloistStatus::Connected("Paired and ready".into()));
            return Ok(());
        }

        let mut pairing_guard = self.pairing_process.lock().unwrap();
        if let Some(proc) = pairing_guard.as_ref() {
            if proc.get_status().map(|(running, _)| running).unwrap_or(false) {
                self.set_status(SoloistStatus::Discovery(
                    "Advertising 'Moosync' via Spotify Connect".into(),
                ));
                return Ok(());
            }
            *pairing_guard = None;
        }

        let freshly_downloaded = match self.ensure_binary_downloaded(is_premium) {
            Ok(downloaded) => downloaded,
            Err(e) => {
                self.set_status(SoloistStatus::Error(e.to_string()));
                return Err(e);
            }
        };

        fs::create_dir_all(SOLOIST_DATA_DIR).map_err(|e| {
            MoosyncError::String(format!("Failed to create soloist data dir: {}", e))
        })?;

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

        let env = Self::build_soloist_env(None)?;
        info!("Spawning Spotify Soloist in pairing mode");
        let child = match spawn_soloist_process(&args, &env, !freshly_downloaded) {
            Ok(c) => c,
            Err(e) => {
                self.set_status(SoloistStatus::Error(e.to_string()));
                return Err(e);
            }
        };

        let status_lock = Arc::clone(&self.status);
        let paired_lock = Arc::clone(&self.is_paired);
        let last_output: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let stdout_last = Arc::clone(&last_output);
        child.on_stdout(move |data| {
            let text = String::from_utf8_lossy(data);
            for line in text.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    info!("[soloist pairing stdout] {}", trimmed);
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
                    warn!("[soloist pairing stderr] {}", trimmed);
                    *stderr_last.lock().unwrap() = Some(trimmed.to_string());
                }
            }
        });
        child.on_exit(move |code| {
            let status = if Self::has_stored_session() {
                *paired_lock.lock().unwrap() = true;
                SoloistStatus::Connected("Paired and ready".into())
            } else {
                let detail = last_output
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|msg| format!(" ({})", msg))
                    .unwrap_or_default();
                SoloistStatus::Error(format!("Pairing exited with code {}{}", code, detail))
            };
            *status_lock.lock().unwrap() = status.clone();
            push_status_preference(&status);
        });

        if let Ok((false, exit_code)) = child.get_status() {
            let err_msg = format!("Pairing exited immediately with code {:?}", exit_code);
            self.set_status(SoloistStatus::Error(err_msg.clone()));
            return Err(MoosyncError::String(err_msg));
        }

        *pairing_guard = Some(child);
        self.set_status(SoloistStatus::Discovery(
            "Advertising 'Moosync' via Spotify Connect".into(),
        ));
        Ok(())
    }

    pub fn poll_pairing_status(&self) -> MoosyncResult<bool> {
        if self.is_paired() {
            self.set_status(SoloistStatus::Connected("Paired and ready".into()));
            return Ok(true);
        }

        let mut pairing_guard = self.pairing_process.lock().unwrap();
        if let Some(proc) = pairing_guard.as_ref() {
            let (running, exit_code) = proc.get_status()?;
            if !running {
                if exit_code == Some(0) {
                    info!("Soloist pairing completed successfully");
                    let mut paired = self.is_paired.lock().unwrap();
                    *paired = true;
                    *pairing_guard = None;
                    self.set_status(SoloistStatus::Connected("Paired and ready".into()));
                    return Ok(true);
                }
                if exit_code == Some(EXPIRATION_EXIT_CODE) {
                    handle_expiration_cleanup();
                    *pairing_guard = None;
                    let msg = "Spotify Soloist build expired (exit code 10).".to_string();
                    self.set_status(SoloistStatus::Error(msg.clone()));
                    return Err(MoosyncError::String(msg));
                }
                warn!("Soloist pairing process exited with code: {:?}", exit_code);
                *pairing_guard = None;
                self.set_status(SoloistStatus::Error(format!(
                    "Pairing exited with code {:?}",
                    exit_code
                )));
                return Ok(false);
            }
            self.set_status(SoloistStatus::Discovery(
                "Advertising 'Moosync' via Spotify Connect".into(),
            ));
            return Ok(false);
        }

        Ok(false)
    }

    pub fn start_soloist(&self, is_premium: bool, api_key: &str) -> MoosyncResult<()> {
        if !is_premium {
            return Err(MoosyncError::String(
                "Spotify Premium is required for Spotify Soloist".into(),
            ));
        }

        if api_key.is_empty() {
            self.set_status(SoloistStatus::Inactive(
                "Soloist API Key not configured".into(),
            ));
            return Err(MoosyncError::String(
                "Soloist API Key is required for Spotify Soloist".into(),
            ));
        }

        self.last_is_premium.store(is_premium, Ordering::SeqCst);
        *self.last_api_key.lock().unwrap() = api_key.to_string();

        let mut freshly_downloaded = self.ensure_binary_downloaded(is_premium)?;

        // Stop any lingering pairing process before starting the playback daemon
        if let Some(pairing_proc) = self.pairing_process.lock().unwrap().take() {
            let _ = pairing_proc.kill();
        }

        let existing_running = {
            let mut proc_guard = self.process.lock().unwrap();
            if let Some(proc) = proc_guard.as_ref() {
                let (running, exit_code) = proc.get_status().unwrap_or((false, None));
                if running {
                    true
                } else {
                    *proc_guard = None;
                    *self.ws.lock().unwrap() = None;
                    self.is_active.store(false, Ordering::SeqCst);
                    self.ws_ready.store(false, Ordering::SeqCst);
                    if exit_code == Some(EXPIRATION_EXIT_CODE) {
                        handle_expiration_cleanup();
                        drop(proc_guard);
                        freshly_downloaded = self.ensure_binary_downloaded(is_premium)?;
                    }
                    false
                }
            } else {
                false
            }
        };

        if existing_running {
            if self.ws.lock().unwrap().is_some() {
                return Ok(());
            }
            if self.ws_ready.load(Ordering::SeqCst) {
                let port = self.get_port();
                if connect_socket_once(
                    &self.ws,
                    &self.is_active,
                    &self.playback_state,
                    port,
                )
                .is_ok()
                {
                    self.restart_attempts.store(0, Ordering::SeqCst);
                    self.set_status(SoloistStatus::Connected("Paired and ready".into()));
                    if self.pending_play.swap(false, Ordering::SeqCst) {
                        let _ = self.play();
                    }
                }
            }
            return Ok(());
        }

        self.restart_attempts.store(0, Ordering::SeqCst);
        let port = self.get_port();
        spawn_soloist_daemon(&self.shared_state(), port, api_key, !freshly_downloaded, false)
    }

    fn recover_soloist(&self) -> MoosyncResult<()> {
        let is_premium = self.last_is_premium.load(Ordering::SeqCst);
        let api_key = self.last_api_key.lock().unwrap().clone();
        if !is_premium || api_key.is_empty() {
            return Err(MoosyncError::String(
                "Soloist WebSocket not connected".into(),
            ));
        }
        self.start_soloist(is_premium, &api_key)
    }

    pub fn connect_and_validate_socket(
        &self,
        port: u16,
        _child: Option<&ChildProcess>,
    ) -> MoosyncResult<()> {
        connect_socket_once(&self.ws, &self.is_active, &self.playback_state, port)
    }

    pub fn load_track(&self, src: &str, song: Option<&Song>) -> MoosyncResult<()> {
        let uri = resolve_spotify_uri(src, song);
        let song_id = resolve_song_id(&uri, song);
        *self.pending_uri.lock().unwrap() = Some(uri);
        *self.pending_song_id.lock().unwrap() = Some(song_id);
        self.playback_state.lock().unwrap().on_load_track();

        let _ = notify_player_event(NotifyPlayerEventRequest {
            event: Some(PlayerEvent {
                event: Some(player_event::Event::Loading(LoadingEvent {})),
            }),
        });

        Ok(())
    }

    pub fn set_audio_config(&self, gapless_enabled: bool) {
        self.gapless_enabled.store(gapless_enabled, Ordering::SeqCst);
    }

    pub fn queue_next_track(&self, src: &str, song: Option<&Song>) -> MoosyncResult<bool> {
        if !self.gapless_enabled.load(Ordering::SeqCst) || !self.is_active.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let uri = resolve_spotify_uri(src, song);
        let song_id = resolve_song_id(&uri, song);
        self.send_command(&SoloistWsCommand {
            uri: Some(&uri),
            ..SoloistWsCommand::new("add_to_queue")
        })?;
        self.playback_state
            .lock()
            .unwrap()
            .on_queue_next(&uri, Some(&song_id));
        Ok(true)
    }

    pub fn play(&self) -> MoosyncResult<()> {
        if !self.is_own_process_running() {
            *self.ws.lock().unwrap() = None;
            self.is_active.store(false, Ordering::SeqCst);
            self.recover_soloist()?;
        }

        if self.ws.lock().unwrap().is_none() {
            if self.is_own_process_running() {
                self.pending_play.store(true, Ordering::SeqCst);
                if self.ws.lock().unwrap().is_none() {
                    return Ok(());
                }
                self.pending_play.store(false, Ordering::SeqCst);
            } else {
                return Err(MoosyncError::String(
                    "Soloist WebSocket not connected".into(),
                ));
            }
        }

        if !self.is_active.load(Ordering::SeqCst) {
            self.send_command(&SoloistWsCommand::new("activate"))?;
            self.is_active.store(true, Ordering::SeqCst);
        }

        let uri = self.pending_uri.lock().unwrap().take();
        let song_id = self.pending_song_id.lock().unwrap().take();
        self.playback_state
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
        self.send_command(&SoloistWsCommand::new("pause"))?;

        let _ = notify_player_event(NotifyPlayerEventRequest {
            event: Some(PlayerEvent {
                event: Some(player_event::Event::Pause(true)),
            }),
        });

        Ok(())
    }

    pub fn stop(&self) -> MoosyncResult<()> {
        self.pending_play.store(false, Ordering::SeqCst);
        *self.pending_uri.lock().unwrap() = None;
        let ended_song_id = {
            let mut state = self.playback_state.lock().unwrap();
            let id = state.current_song_id();
            state.on_stop();
            id
        }
        .or_else(|| self.pending_song_id.lock().unwrap().take());
        *self.pending_song_id.lock().unwrap() = None;
        self.send_command(&SoloistWsCommand::new("pause"))?;

        if let Some(song_id) = ended_song_id
            && !song_id.is_empty()
        {
            let _ = notify_player_event(NotifyPlayerEventRequest {
                event: Some(PlayerEvent {
                    event: Some(player_event::Event::Ended(song_id)),
                }),
            });
        }

        Ok(())
    }

    pub fn seek(&self, position: Option<ProtoDuration>) -> MoosyncResult<()> {
        let ms = position
            .map(|d| (d.seconds as u64 * 1000) + (d.nanos as u64 / 1_000_000))
            .unwrap_or(0);

        self.playback_state.lock().unwrap().on_seek(ms);
        self.send_command(&SoloistWsCommand {
            position_ms: Some(ms),
            ..SoloistWsCommand::new("seek")
        })?;

        let _ = notify_player_event(NotifyPlayerEventRequest {
            event: Some(PlayerEvent {
                event: Some(player_event::Event::TimeUpdate(duration_to_proto(
                    Duration::from_millis(ms),
                ))),
            }),
        });

        Ok(())
    }

    pub fn set_volume(&self, volume: u32) -> MoosyncResult<()> {
        self.send_command(&SoloistWsCommand {
            volume: Some(volume),
            ..SoloistWsCommand::new("set_volume")
        })?;
        Ok(())
    }

    fn is_own_process_running(&self) -> bool {
        let guard = self.process.lock().unwrap();
        guard
            .as_ref()
            .is_some_and(|p| p.get_status().map(|(r, _)| r).unwrap_or(false))
    }

    fn send_command(&self, cmd: &SoloistWsCommand) -> MoosyncResult<()> {
        if !self.is_own_process_running() {
            *self.ws.lock().unwrap() = None;
            self.is_active.store(false, Ordering::SeqCst);
            self.recover_soloist()?;
        }

        match send_ws_command(&self.ws, cmd) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                *self.ws.lock().unwrap() = None;
                self.is_active.store(false, Ordering::SeqCst);
                if self.recover_soloist().is_ok() && self.ws.lock().unwrap().is_some() {
                    send_ws_command(&self.ws, cmd)
                } else {
                    Err(first_err)
                }
            }
        }
    }
}

fn send_ws_command(
    ws: &Arc<Mutex<Option<WebSocketClient>>>,
    cmd: &SoloistWsCommand,
) -> MoosyncResult<()> {
    let ws_guard = ws.lock().unwrap();
    let client = ws_guard
        .as_ref()
        .ok_or_else(|| MoosyncError::String("Soloist WebSocket not connected".into()))?;

    let payload = serde_json::to_string(cmd)
        .map_err(|e| MoosyncError::String(format!("Serialization error: {}", e)))?;

    client.send_text(payload)?;
    Ok(())
}

fn spawn_soloist_process(
    args: &[&str],
    env: &HashMap<String, String>,
    allow_retry: bool,
) -> MoosyncResult<ChildProcess> {
    spawn_with_hash_mismatch_retry(
        allow_retry,
        || {
            let bin_path = SoloistPlayer::soloist_bin_path();
            spawn_process(&bin_path, args, env)
        },
        |err| is_hash_mismatch_error(&err.to_string()),
        || {
            warn!("Soloist binary hash mismatch; refreshing cached binary and retrying once");
            SoloistPlayer::refresh_soloist_binary()
        },
        || {
            warn!("Soloist binary hash mismatch persisted after refresh; removing cached binaries");
            cleanup_all_soloist_binaries(Path::new(SOLOIST_BIN_DIR));
        },
    )
}

fn ensure_aaudio_sink_started_for(
    aaudio_process: &Arc<Mutex<Option<ChildProcess>>>,
    allow_retry: bool,
) -> MoosyncResult<()> {
    let mut sink_guard = aaudio_process.lock().unwrap();
    if let Some(proc) = sink_guard.as_ref() {
        if proc.get_status().map(|(running, _)| running).unwrap_or(false) {
            return Ok(());
        }
        *sink_guard = None;
    }
    let args = ["--socket", PW_ANDROID_SOCK_PATH];
    let env = HashMap::new();
    info!("Spawning AAudio sink for Spotify Soloist");
    let child = spawn_with_hash_mismatch_retry(
        allow_retry,
        || spawn_process(AAUDIO_SINK_BIN_PATH, &args, &env),
        |err| is_hash_mismatch_error(&err.to_string()),
        || {
            warn!("AAudio sink binary hash mismatch; re-syncing bundled binary and retrying once");
            let platform = get_platform()?;
            SoloistPlayer::extract_aaudio_sink(&platform.arch)
        },
        || {
            warn!("AAudio sink binary hash mismatch persisted after refresh; removing cached binary");
            let _ = fs::remove_file(AAUDIO_SINK_BIN_PATH);
        },
    )?;
    let sink_slot = Arc::clone(aaudio_process);
    let child_id = child.id;
    child.on_stderr(|data| {
        let text = String::from_utf8_lossy(data);
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                warn!("[aaudio_sink] {}", trimmed);
            }
        }
    });
    child.on_exit(move |code| {
        warn!("AAudio sink exited with code {}", code);
        let mut guard = sink_slot.lock().unwrap();
        if guard.as_ref().is_some_and(|p| p.id == child_id) {
            *guard = None;
        }
    });
    *sink_guard = Some(child);
    Ok(())
}

fn spawn_soloist_daemon(
    state: &SharedSoloistState,
    port: u16,
    api_key: &str,
    allow_retry_soloist: bool,
    allow_retry_aaudio: bool,
) -> MoosyncResult<()> {
    fs::create_dir_all(SOLOIST_DATA_DIR).map_err(|e| {
        MoosyncError::String(format!("Failed to create soloist data dir: {}", e))
    })?;

    let is_android = get_platform()
        .map(|p| p.os == "android")
        .unwrap_or(false);
    let ws_arg = format!("127.0.0.1:{}", port);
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

    if is_android {
        ensure_aaudio_sink_started_for(&state.aaudio_process, allow_retry_aaudio)?;
    }

    let env = SoloistPlayer::build_soloist_env(Some(api_key))?;

    info!("Spawning Spotify Soloist on ws port {}", port);
    let child = spawn_soloist_process(&args, &env, allow_retry_soloist)?;

    let (running, exit_code) = child.get_status().unwrap_or((true, None));
    if !running {
        if exit_code == Some(EXPIRATION_EXIT_CODE) {
            handle_expiration_cleanup();
            return Err(MoosyncError::String(
                "Spotify Soloist build expired (exit code 10).".into(),
            ));
        }
        let err_msg = format!(
            "Spotify Soloist exited immediately (exit code: {:?})",
            exit_code
        );
        let status = SoloistStatus::Error(err_msg.clone());
        *state.status.lock().unwrap() = status.clone();
        push_status_preference(&status);
        return Err(MoosyncError::String(err_msg));
    }

    let child_id = child.id;
    let ctx = SoloistConnectContext {
        process_id: child_id,
        process: Arc::clone(&state.process),
        ws: Arc::clone(&state.ws),
        is_active: Arc::clone(&state.is_active),
        connected: Arc::new(AtomicBool::new(false)),
        ws_ready: Arc::clone(&state.ws_ready),
        bind_failed: Arc::new(AtomicBool::new(false)),
        pending_uri: Arc::clone(&state.pending_uri),
        pending_song_id: Arc::clone(&state.pending_song_id),
        pending_play: Arc::clone(&state.pending_play),
        status: Arc::clone(&state.status),
        is_paired: Arc::clone(&state.is_paired),
        port: Arc::clone(&state.port),
        restart_attempts: Arc::clone(&state.restart_attempts),
        last_api_key: Arc::clone(&state.last_api_key),
        last_is_premium: Arc::clone(&state.last_is_premium),
        aaudio_process: Arc::clone(&state.aaudio_process),
        last_error_line: Arc::new(Mutex::new(None)),
        playback_state: Arc::clone(&state.playback_state),
    };

    let stderr_ctx = ctx.clone();
    child.on_stderr(move |data| stderr_ctx.on_output(data));

    let stdout_ctx = ctx.clone();
    child.on_stdout(move |data| stdout_ctx.on_output(data));

    let exit_ctx = ctx.clone();
    child.on_exit(move |code| exit_ctx.on_exit(code));

    *state.process.lock().unwrap() = Some(child);
    state.ws_ready.store(false, Ordering::SeqCst);

    if connect_socket_once(
        &state.ws,
        &state.is_active,
        &state.playback_state,
        port,
    )
    .is_ok()
    {
        ctx.connected.store(true, Ordering::SeqCst);
        *state.is_paired.lock().unwrap() = true;
        let status = SoloistStatus::Connected("Paired and ready".into());
        *state.status.lock().unwrap() = status.clone();
        push_status_preference(&status);
    } else {
        let status = SoloistStatus::Connected("Waiting for Soloist...".into());
        *state.status.lock().unwrap() = status.clone();
        push_status_preference(&status);
    }

    Ok(())
}

pub fn resolve_song_id(uri: &str, song: Option<&Song>) -> String {
    if let Some(id) = song
        .and_then(|s| s.song.as_ref())
        .and_then(|d| d.id.as_deref())
        .filter(|id| !id.is_empty())
    {
        return id.to_string();
    }
    uri_to_song_id(uri)
}

pub fn resolve_spotify_uri(src: &str, song: Option<&Song>) -> String {
    if src.starts_with("spotify:track:") {
        return src.to_string();
    }
    if let Some(inner) = song.and_then(|s| s.song.as_ref()) {
        if let Some(id) = inner.id.as_deref() {
            if let Some(raw_id) = id.strip_prefix("app.moosync.spotify:") {
                return format!("spotify:track:{}", raw_id);
            }
        }
    }
    src.to_string()
}

pub fn handle_expiration_cleanup() {
    warn!("Cleaning up expired Spotify Soloist binary");
    cleanup_all_soloist_binaries(Path::new(SOLOIST_BIN_DIR));
}

fn emit_player_event(event: player_event::Event) {
    let _ = notify_player_event(NotifyPlayerEventRequest {
        event: Some(PlayerEvent { event: Some(event) }),
    });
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
                emit_player_event(player_event::Event::Loading(LoadingEvent {}))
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
    is_active: &Arc<AtomicBool>,
    playback_state: &Arc<Mutex<SoloistPlaybackState>>,
) {
    let Ok(resp) = serde_json::from_str::<SoloistWsResponse>(text) else {
        return;
    };

    let actions = playback_state.lock().unwrap().handle_response(
        resp,
        is_active,
        SOLOIST_DEVICE_NAME,
    );
    execute_soloist_actions(actions, client, status_cmd, pause_cmd);
}

fn connect_socket_once(
    ws_slot: &Arc<Mutex<Option<WebSocketClient>>>,
    is_active: &Arc<AtomicBool>,
    playback_state: &Arc<Mutex<SoloistPlaybackState>>,
    port: u16,
) -> MoosyncResult<()> {
    let ws_url = format!("ws://127.0.0.1:{}", port);
    info!("Connecting to Soloist WebSocket at {}", ws_url);

    let status_cmd = serde_json::to_string(&SoloistWsCommand::new("get_state"))
        .map_err(|e| MoosyncError::String(e.to_string()))?;
    let pause_cmd = serde_json::to_string(&SoloistWsCommand::new("pause"))
        .map_err(|e| MoosyncError::String(e.to_string()))?;

    let client = WebSocketClient::connect(&ws_url)?;
    let status_cmd_clone = status_cmd.clone();
    let pause_cmd_clone = pause_cmd;
    let client_for_msg = client.clone();
    let is_active_for_msg = Arc::clone(is_active);
    let playback_state_for_msg = Arc::clone(playback_state);
    client.on_message(move |msg| {
        if let WebSocketMessage::Text(text) = msg {
            info!("Received msg from Soloist WebSocket: {}", text);
            handle_ws_message(
                &text,
                &client_for_msg,
                &status_cmd_clone,
                &pause_cmd_clone,
                &is_active_for_msg,
                &playback_state_for_msg,
            );
        }
    });
    let ws_slot_for_close = Arc::clone(ws_slot);
    let is_active_for_close = Arc::clone(is_active);
    client.on_close(move |event| {
        warn!("Soloist WebSocket closed: {:?}", event);
        *ws_slot_for_close.lock().unwrap() = None;
        is_active_for_close.store(false, Ordering::SeqCst);
    });
    client.send_text(&status_cmd)?;

    *ws_slot.lock().unwrap() = Some(client);
    Ok(())
}
