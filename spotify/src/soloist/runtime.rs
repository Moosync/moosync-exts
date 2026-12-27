use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use moosync_edk::{
    api::register_user_preference,
    types::{
        ChildProcess, PreferenceItem, PreferenceType, PreferenceValue,
        RegisterUserPreferenceRequest, StatusDot, StatusDotColor, StatusDotList, WebSocketClient,
        preference_value,
    },
    warn,
};

use super::binary_paths::{SOLOIST_BIN_DIR, cleanup_all_soloist_binaries};
use super::parser::DEFAULT_WS_PORT;
use super::prefs::SoloistAudioQuality;
use super::state::SoloistPlaybackState;

pub const AAUDIO_SINK_BIN_PATH: &str = "/cache/bin/aaudio_sink";
pub const SOLOIST_GLIBC_DIR: &str = "/cache/glibc";
pub const PW_ANDROID_SOCK_PATH: &str = "@moosync_pw_aaudio";
pub const SOLOIST_DATA_DIR: &str = "/cache/soloist_data";
pub const SOLOIST_CACHE_DIR: &str = "/cache/soloist_data/cache";
pub const SOLOIST_DEVICE_NAME: &str = "Moosync";
pub const EXPIRATION_EXIT_CODE: i32 = 10;
pub const MAX_RESTART_ATTEMPTS: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoloistStatus {
    Inactive(String),
    Discovery(String),
    Connected(String),
    Error(String),
}

pub(super) struct SoloistSession {
    pub(super) port: u16,
    pub(super) is_paired: bool,
    pub(super) status: SoloistStatus,
    pub(super) pending_uri: Option<String>,
    pub(super) pending_song_id: Option<String>,
    pub(super) last_api_key: String,
    pub(super) audio_quality: SoloistAudioQuality,
    pub(super) applied_audio_quality: Option<SoloistAudioQuality>,
    pub(super) clear_quality_on_default: bool,
}

pub(super) struct SoloistRuntime {
    pub(super) pairing_process: Mutex<Option<ChildProcess>>,
    pub(super) process: Mutex<Option<ChildProcess>>,
    pub(super) aaudio_process: Mutex<Option<ChildProcess>>,
    pub(super) ws: Mutex<Option<WebSocketClient>>,
    pub(super) playback: Mutex<SoloistPlaybackState>,
    pub(super) session: Mutex<SoloistSession>,
    pub(super) is_active: AtomicBool,
    pub(super) awaiting_auth: AtomicBool,
    pub(super) ws_ready: AtomicBool,
    pub(super) gapless_enabled: AtomicBool,
    pub(super) pending_play: AtomicBool,
    pub(super) pending_restart: AtomicBool,
    pub(super) last_is_premium: AtomicBool,
    pub(super) session_lock_conflict: AtomicBool,
    pub(super) daemon_started: AtomicBool,
    pub(super) daemon_failed: AtomicBool,
    pub(super) pairing_failed: AtomicBool,
    pub(super) restart_attempts: AtomicU32,
}

impl SoloistRuntime {
    pub(super) fn new() -> Self {
        let is_paired = Self::has_stored_session();
        let status = if is_paired {
            SoloistStatus::Connected("Paired and ready".into())
        } else {
            SoloistStatus::Inactive("Not running".into())
        };
        Self {
            pairing_process: Mutex::new(None),
            process: Mutex::new(None),
            aaudio_process: Mutex::new(None),
            ws: Mutex::new(None),
            playback: Mutex::new(SoloistPlaybackState::new()),
            session: Mutex::new(SoloistSession {
                port: DEFAULT_WS_PORT,
                is_paired,
                status,
                pending_uri: None,
                pending_song_id: None,
                last_api_key: String::new(),
                audio_quality: SoloistAudioQuality::Default,
                applied_audio_quality: None,
                clear_quality_on_default: false,
            }),
            is_active: AtomicBool::new(false),
            awaiting_auth: AtomicBool::new(false),
            ws_ready: AtomicBool::new(false),
            gapless_enabled: AtomicBool::new(true),
            pending_play: AtomicBool::new(false),
            pending_restart: AtomicBool::new(false),
            last_is_premium: AtomicBool::new(false),
            session_lock_conflict: AtomicBool::new(false),
            daemon_started: AtomicBool::new(false),
            daemon_failed: AtomicBool::new(false),
            pairing_failed: AtomicBool::new(false),
            restart_attempts: AtomicU32::new(0),
        }
    }

    pub(super) fn set_status(&self, status: SoloistStatus) {
        self.session.lock().unwrap().status = status.clone();
        push_status_preference(&status);
    }

    pub(super) fn status_preference_item(&self) -> PreferenceItem {
        let mut status = self.session.lock().unwrap().status.clone();
        if matches!(status, SoloistStatus::Discovery(_)) {
            if let Ok(mut guard) = self.pairing_process.try_lock()
                && let Some(proc) = guard.as_ref()
            {
                match proc.get_status() {
                    Ok((false, exit_code)) => {
                        *guard = None;
                        status = if Self::has_stored_session() {
                            SoloistStatus::Connected("Paired and ready".into())
                        } else {
                            SoloistStatus::Error(format!("Pairing exited with code {exit_code:?}"))
                        };
                        self.session.lock().unwrap().status = status.clone();
                    }
                    Err(_) => {
                        *guard = None;
                        status = if Self::has_stored_session() {
                            SoloistStatus::Connected("Paired and ready".into())
                        } else {
                            SoloistStatus::Error("Pairing process exited".into())
                        };
                        self.session.lock().unwrap().status = status.clone();
                    }
                    Ok((true, _)) => {}
                }
            }
        } else if matches!(status, SoloistStatus::Connected(_))
            && let Ok(mut guard) = self.process.try_lock()
            && let Some(proc) = guard.as_ref()
        {
            match proc.get_status() {
                Ok((false, exit_code)) => {
                    *guard = None;
                    status =
                        SoloistStatus::Error(format!("Spotify Soloist exited (code: {exit_code:?})"));
                    self.session.lock().unwrap().status = status.clone();
                }
                Err(_) => {
                    *guard = None;
                    status = SoloistStatus::Error("Spotify Soloist exited".into());
                    self.session.lock().unwrap().status = status.clone();
                }
                Ok((true, _)) => {}
            }
        }
        build_status_preference_item(&status)
    }

    pub(super) fn is_paired(&self) -> bool {
        let mut session = self.session.lock().unwrap();
        if !session.is_paired && Self::has_stored_session() {
            session.is_paired = true;
        }
        session.is_paired
    }

    pub(super) fn has_stored_session() -> bool {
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

    pub(super) fn port(&self) -> u16 {
        self.session.lock().unwrap().port
    }

    pub(super) fn set_port(&self, port: u16) {
        self.session.lock().unwrap().port = port;
    }

    pub(super) fn set_audio_quality(&self, quality: SoloistAudioQuality, explicit_change: bool) {
        let mut session = self.session.lock().unwrap();
        session.audio_quality = quality;
        if quality != SoloistAudioQuality::Default {
            session.clear_quality_on_default = false;
        } else if explicit_change {
            session.clear_quality_on_default = true;
        }
    }

    pub(super) fn is_playing(&self) -> bool {
        self.is_own_process_running()
            && (self.playback.lock().unwrap().is_playing()
                || self.pending_play.load(Ordering::SeqCst))
    }

    pub(super) fn is_current_ws(&self, connection_id: u64) -> bool {
        self.ws
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|client| client.connection_id == connection_id)
    }

    pub(super) fn clear_connection_state(&self) {
        *self.ws.lock().unwrap() = None;
        self.is_active.store(false, Ordering::SeqCst);
        self.awaiting_auth.store(false, Ordering::SeqCst);
        self.ws_ready.store(false, Ordering::SeqCst);
        self.playback.lock().unwrap().on_disconnect();
    }

    pub(super) fn is_own_process_running(&self) -> bool {
        let guard = self.process.lock().unwrap();
        guard
            .as_ref()
            .is_some_and(|p| p.get_status().map(|(running, _)| running).unwrap_or(false))
    }
}

pub(super) fn cleanup_expired_binaries() {
    warn!("Cleaning up expired Spotify Soloist binary");
    cleanup_all_soloist_binaries(Path::new(SOLOIST_BIN_DIR));
}

pub(super) fn build_status_preference_item(status: &SoloistStatus) -> PreferenceItem {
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

pub(super) fn push_status_preference(status: &SoloistStatus) {
    let _ = register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![build_status_preference_item(status)],
    });
}
