use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::path::Path;

use flate2::read::GzDecoder;
use moosync_edk::{MoosyncError, MoosyncResult};
use tar::Archive;
use zip::ZipArchive;

pub use super::elf_align::align_elf_16k_if_needed;

// Platform tags sourced from Rust std documentation:
// https://doc.rust-lang.org/std/env/consts/constant.OS.html
// https://doc.rust-lang.org/std/env/consts/constant.ARCH.html
// Soloist download archives documentation:
// https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates
pub fn get_soloist_download_url(os: &str, arch: &str) -> MoosyncResult<String> {
    let archive_name = match (os, arch) {
        ("linux" | "android", "x86_64") => "soloist_release_x86_64.tar.gz",
        ("linux" | "android", "aarch64") => "soloist_release_arm64.tar.gz",
        ("darwin" | "macos", "x86_64") => "soloist_release_osx_x86_64.tar.gz",
        ("darwin" | "macos", "aarch64") => "soloist_release_osx_arm64.tar.gz",
        ("windows", "x86_64") => "soloist_release_windows_x86_64.zip",
        _ => {
            return Err(MoosyncError::String(format!(
                "Unsupported platform for Spotify Soloist: os={os}, arch={arch}"
            )));
        }
    };
    Ok(format!("https://soloist-builds.spotifycdn.com/{archive_name}"))
}

fn is_soloist_binary_entry(name: &str) -> bool {
    name == "soloist"
        || name == "soloist.exe"
        || name.ends_with("/soloist")
        || name.ends_with("/soloist.exe")
}

fn is_changelog_entry(name: &str) -> bool {
    name == "CHANGELOG.md" || name.ends_with("/CHANGELOG.md")
}

fn extract_zip_archive(archive_bytes: &[u8], dest_path: &Path) -> MoosyncResult<Option<String>> {
    let mut archive = ZipArchive::new(Cursor::new(archive_bytes))
        .map_err(|e| MoosyncError::String(format!("Failed to read zip archive: {e}")))?;
    let mut found_binary = false;
    let mut changelog = None;

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| MoosyncError::String(format!("Failed to read zip entry: {e}")))?;
        let name = file.name().to_string();
        if !found_binary && is_soloist_binary_entry(&name) {
            let mut out = File::create(dest_path).map_err(|e| {
                MoosyncError::String(format!("Failed to create soloist binary file: {e}"))
            })?;
            io::copy(&mut file, &mut out).map_err(|e| {
                MoosyncError::String(format!("Failed to write soloist binary file: {e}"))
            })?;
            found_binary = true;
        } else if changelog.is_none() && is_changelog_entry(&name) {
            let mut contents = String::new();
            if file.read_to_string(&mut contents).is_ok() {
                changelog = Some(contents);
            }
        }
        if found_binary && changelog.is_some() {
            break;
        }
    }

    if !found_binary {
        return Err(MoosyncError::String(
            "soloist binary not found in zip archive".into(),
        ));
    }
    Ok(changelog)
}

fn extract_tar_gz_archive(archive_bytes: &[u8], dest_path: &Path) -> MoosyncResult<Option<String>> {
    let gz = GzDecoder::new(Cursor::new(archive_bytes));
    let mut archive = Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| MoosyncError::String(format!("Failed to read tar.gz entries: {e}")))?;
    let mut found_binary = false;
    let mut changelog = None;

    for entry in entries {
        let mut entry = entry
            .map_err(|e| MoosyncError::String(format!("Failed to read tar.gz entry: {e}")))?;
        let file_name = entry
            .path()
            .map_err(|e| MoosyncError::String(format!("Failed to read tar.gz path: {e}")))?
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string);

        if !found_binary && file_name.as_deref() == Some("soloist") {
            let mut out = File::create(dest_path).map_err(|e| {
                MoosyncError::String(format!("Failed to create soloist binary file: {e}"))
            })?;
            io::copy(&mut entry, &mut out).map_err(|e| {
                MoosyncError::String(format!("Failed to write soloist binary file: {e}"))
            })?;
            found_binary = true;
        } else if changelog.is_none() && file_name.as_deref() == Some("CHANGELOG.md") {
            let mut contents = String::new();
            if entry.read_to_string(&mut contents).is_ok() {
                changelog = Some(contents);
            }
        }
        if found_binary && changelog.is_some() {
            break;
        }
    }

    if !found_binary {
        return Err(MoosyncError::String(
            "soloist binary not found in tar.gz archive".into(),
        ));
    }
    Ok(changelog)
}

/// Extracts the Soloist binary into `dest_path` (atomically via `.tmp`) and returns
/// the bundled `CHANGELOG.md` text if present, all in a single decompression pass.
pub fn extract_soloist_archive(
    archive_bytes: &[u8],
    is_zip: bool,
    dest_path: &Path,
) -> MoosyncResult<Option<String>> {
    let tmp_path = dest_path.with_extension("tmp");
    let res = if is_zip {
        extract_zip_archive(archive_bytes, &tmp_path)
    } else {
        extract_tar_gz_archive(archive_bytes, &tmp_path)
    };
    let changelog = match res {
        Ok(changelog) => changelog,
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    };
    fs::rename(&tmp_path, dest_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        MoosyncError::String(format!("Failed to finalize soloist binary: {e}"))
    })?;
    Ok(changelog)
}
