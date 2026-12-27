use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Mutex;

use flate2::read::GzDecoder;
use futures::executor::block_on;
use moosync_edk::{MoosyncError, MoosyncResult, api::get_platform, info};
use reqwest::Client;
use tar::Archive;

use super::binary_paths::{
    SOLOIST_BIN_DIR, SOLOIST_BIN_PATH, find_soloist_binary, install_soloist_binary,
    parse_changelog_version, sync_bundled_binary,
};
use super::downloader::{
    align_elf_16k_if_needed, extract_soloist_archive, get_soloist_download_url,
};
use super::runtime::{
    AAUDIO_SINK_BIN_PATH, PW_ANDROID_SOCK_PATH, SOLOIST_GLIBC_DIR, cleanup_expired_binaries,
};

const EXTRACT_TMP_NAME: &str = ".soloist_extract";
const DOWNLOAD_ALREADY_ATTEMPTED_ERR: &str =
    "Spotify Soloist binary download already attempted in this session";

pub(super) static SOLOIST_PROVISION_STATE: Mutex<Option<Result<(), String>>> = Mutex::new(None);

fn record_provision_error(err: &MoosyncError) {
    *SOLOIST_PROVISION_STATE.lock().unwrap() = Some(Err(err.to_string()));
}

pub(super) fn soloist_bin_path() -> String {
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
    let archive_path = bundled_glibc_path(arch).ok_or_else(|| {
        MoosyncError::String(format!("Bundled glibc not yet available for arch: {arch}"))
    })?;
    let archive_file = File::open(archive_path).map_err(|e| {
        MoosyncError::String(format!("Failed to open bundled glibc {archive_path}: {e}"))
    })?;
    fs::create_dir_all(glibc_dir)
        .map_err(|e| MoosyncError::String(format!("Failed to create glibc directory: {e}")))?;

    let mut archive = Archive::new(GzDecoder::new(archive_file));
    let entries = archive
        .entries()
        .map_err(|e| MoosyncError::String(format!("Failed to read bundled glibc entries: {e}")))?;
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| {
            MoosyncError::String(format!("Failed to read bundled glibc entry: {e}"))
        })?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let entry_path = entry.path().map_err(|e| {
            MoosyncError::String(format!("Failed to read bundled glibc entry path: {e}"))
        })?;
        let Some(file_name) = entry_path.file_name() else {
            continue;
        };
        let dest = glibc_dir.join(file_name);
        let mut out_file = File::create(&dest)
            .map_err(|e| MoosyncError::String(format!("Failed to create {}: {e}", dest.display())))?;
        io::copy(&mut entry, &mut out_file)
            .map_err(|e| MoosyncError::String(format!("Failed to write {}: {e}", dest.display())))?;
    }
    Ok(())
}

pub(super) fn extract_aaudio_sink(arch: &str) -> MoosyncResult<()> {
    let sink_path = Path::new(AAUDIO_SINK_BIN_PATH);
    let Some(bundled_path) = bundled_aaudio_sink_path(arch) else {
        return Ok(());
    };
    sync_bundled_binary(Path::new(bundled_path), sink_path)
        .map_err(|e| MoosyncError::String(format!("Failed to sync aaudio_sink binary: {e}")))?;
    Ok(())
}

pub(super) fn download_soloist_binary() -> MoosyncResult<()> {
    let platform = get_platform()?;
    let is_android = platform.os == "android";
    let bin_dir = Path::new(SOLOIST_BIN_DIR);

    info!("Downloading Spotify Soloist binary");
    let target_url = get_soloist_download_url(&platform.os, &platform.arch)?;

    let bytes = block_on(async {
        let resp = Client::new()
            .get(&target_url)
            .send()
            .await
            .map_err(|e| MoosyncError::String(format!("Failed to fetch soloist binary: {e}")))?;
        if !resp.status().is_success() {
            return Err(MoosyncError::String(format!(
                "Failed to fetch soloist binary: HTTP {}",
                resp.status()
            )));
        }
        resp.bytes()
            .await
            .map_err(|e| MoosyncError::String(format!("Failed to read soloist bytes: {e}")))
    })?;

    fs::create_dir_all(bin_dir)
        .map_err(|e| MoosyncError::String(format!("Failed to create bin directory: {e}")))?;

    let is_zip = target_url.ends_with(".zip");
    let staged_path = bin_dir.join(EXTRACT_TMP_NAME);
    let changelog = extract_soloist_archive(&bytes, is_zip, &staged_path)?;

    let version = changelog.as_deref().and_then(parse_changelog_version);
    let installed_path = install_soloist_binary(
        bin_dir,
        &staged_path,
        version.as_deref(),
        is_android,
        align_elf_16k_if_needed,
    )
    .map_err(|e| {
        let _ = fs::remove_file(&staged_path);
        MoosyncError::String(format!("Failed to install soloist binary: {e}"))
    })?;
    let installed_name = installed_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("soloist");
    info!("Spotify Soloist binary downloaded successfully (file: {installed_name})");
    Ok(())
}

pub(super) fn refresh_soloist_binary() -> MoosyncResult<()> {
    let mut state = SOLOIST_PROVISION_STATE.lock().unwrap();
    if let Some(Err(ref err)) = *state {
        return Err(MoosyncError::String(err.clone()));
    }
    if state.is_some() {
        return Err(MoosyncError::String(DOWNLOAD_ALREADY_ATTEMPTED_ERR.into()));
    }
    *state = Some(Ok(()));
    drop(state);

    cleanup_expired_binaries();
    download_soloist_binary().map_err(|err| {
        record_provision_error(&err);
        err
    })
}

pub(super) fn ensure_binary_downloaded(is_premium: bool) -> MoosyncResult<bool> {
    if let Some(Err(ref err)) = *SOLOIST_PROVISION_STATE.lock().unwrap() {
        return Err(MoosyncError::String(err.clone()));
    }
    if !is_premium {
        return Err(MoosyncError::String(
            "Spotify Premium is required to download and use Spotify Soloist".into(),
        ));
    }

    let platform = get_platform()?;
    let is_android = platform.os == "android";
    if is_android {
        if let Err(err) = extract_glibc_archive(&platform.arch) {
            record_provision_error(&err);
            return Err(err);
        }
        if let Err(err) = extract_aaudio_sink(&platform.arch) {
            record_provision_error(&err);
            return Err(err);
        }
    }
    if find_soloist_binary(Path::new(SOLOIST_BIN_DIR), is_android).is_some() {
        return Ok(false);
    }

    let mut state = SOLOIST_PROVISION_STATE.lock().unwrap();
    if let Some(Err(ref err)) = *state {
        return Err(MoosyncError::String(err.clone()));
    }
    if state.is_some() {
        return Err(MoosyncError::String(DOWNLOAD_ALREADY_ATTEMPTED_ERR.into()));
    }
    *state = Some(Ok(()));
    drop(state);

    download_soloist_binary()
        .map(|()| true)
        .map_err(|err| {
            record_provision_error(&err);
            err
        })
}

pub(super) fn build_soloist_env(api_key: Option<&str>) -> HashMap<String, String> {
    let mut env = HashMap::new();
    if let Some(key) = api_key {
        env.insert("SPOTIFY_SOLOIST_API_KEY".to_string(), key.to_string());
    }
    if let Ok(platform) = get_platform()
        && platform.os == "android"
    {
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
    env
}
