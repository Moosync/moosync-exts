use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

pub const SOLOIST_BIN_DIR: &str = "/cache/bin";
pub const SOLOIST_BIN_PATH: &str = "/cache/bin/soloist";
pub const SOLOIST_ALIGNED_BIN_PATH: &str = "/cache/bin/soloist_aligned";
pub const LEGACY_SOLOIST_ANDROID_X86_64_BIN_PATH: &str = "/cache/bin/soloist_android_x86_64";

const SOLOIST_PREFIX: &str = "soloist_";
const SOLOIST_ALIGNED_PREFIX: &str = "soloist_aligned_";

pub fn parse_changelog_version(changelog: &str) -> Option<String> {
    for line in changelog.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("## Release ") else {
            continue;
        };
        let version = rest.split_whitespace().next()?;
        if !version.is_empty()
            && version
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '+'))
        {
            return Some(version.to_string());
        }
    }
    None
}

pub fn short_binary_hash(data: &[u8]) -> String {
    let digest = Sha1::digest(data);
    format!(
        "{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

pub fn build_soloist_tag(version: Option<&str>, content_hash: Option<&str>) -> Option<String> {
    match (
        version.filter(|v| !v.is_empty()),
        content_hash.filter(|h| !h.is_empty()),
    ) {
        (Some(ver), Some(hash)) => Some(format!("{ver}_{hash}")),
        (Some(ver), None) => Some(ver.to_string()),
        (None, Some(hash)) => Some(hash.to_string()),
        (None, None) => None,
    }
}

pub fn soloist_binary_filename(aligned: bool, tag: Option<&str>) -> String {
    match (aligned, tag.filter(|t| !t.is_empty())) {
        (true, Some(t)) => format!("{SOLOIST_ALIGNED_PREFIX}{t}"),
        (false, Some(t)) => format!("{SOLOIST_PREFIX}{t}"),
        (true, None) => "soloist_aligned".to_string(),
        (false, None) => "soloist".to_string(),
    }
}

fn collect_versioned_candidates(bin_dir: &Path, aligned: bool) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(bin_dir) else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".tmp") {
            continue;
        }
        let matches = if aligned {
            name.starts_with(SOLOIST_ALIGNED_PREFIX)
        } else {
            name.starts_with(SOLOIST_PREFIX)
                && !name.starts_with(SOLOIST_ALIGNED_PREFIX)
                && name != "soloist_android_x86_64"
        };
        if !matches {
            continue;
        }
        candidates.push((name.to_string(), path));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates
}

pub fn find_soloist_binary(bin_dir: &Path, is_android: bool) -> Option<PathBuf> {
    if is_android {
        if let Some((_, path)) = collect_versioned_candidates(bin_dir, true).into_iter().next() {
            return Some(path);
        }
    }
    collect_versioned_candidates(bin_dir, false)
        .into_iter()
        .next()
        .map(|(_, path)| path)
}

pub fn cleanup_all_soloist_binaries(bin_dir: &Path) {
    let Ok(entries) = fs::read_dir(bin_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == "soloist"
            || name == "soloist_aligned"
            || name == "soloist_android_x86_64"
            || name.starts_with(SOLOIST_PREFIX)
        {
            let _ = fs::remove_file(&path);
        }
    }
}

pub fn resolve_soloist_bin_path<'a>(
    is_android: bool,
    bin_path: &'a Path,
    aligned_path: &'a Path,
) -> &'a Path {
    if is_android && aligned_path.exists() {
        return aligned_path;
    }
    bin_path
}

pub fn has_soloist_binary(is_android: bool, bin_path: &Path, aligned_path: &Path) -> bool {
    if is_android {
        return aligned_path.exists() || bin_path.exists();
    }
    bin_path.exists()
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

pub fn install_soloist_binary<F>(
    bin_dir: &Path,
    staged_path: &Path,
    version: Option<&str>,
    is_android: bool,
    align_fn: F,
) -> io::Result<PathBuf>
where
    F: FnOnce(&[u8]) -> Option<Vec<u8>>,
{
    let raw = fs::read(staged_path)?;
    let (aligned, final_bytes) = if is_android {
        match align_fn(&raw) {
            Some(aligned_bytes) => (true, aligned_bytes),
            None => (false, raw),
        }
    } else {
        (false, raw)
    };

    let hash_tag = short_binary_hash(&final_bytes);
    let tag = build_soloist_tag(version, Some(&hash_tag));
    let dest_path = bin_dir.join(soloist_binary_filename(aligned, tag.as_deref()));

    cleanup_all_soloist_binaries(bin_dir);
    let tmp_path = dest_path.with_extension("tmp");
    if let Err(err) = fs::write(&tmp_path, &final_bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, &dest_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    remove_if_exists(staged_path)?;
    Ok(dest_path)
}

pub fn cleanup_soloist_binaries(bin_path: &Path, aligned_path: &Path, legacy_path: &Path) {
    let _ = fs::remove_file(bin_path);
    let _ = fs::remove_file(aligned_path);
    let _ = fs::remove_file(legacy_path);
}

pub fn sync_bundled_binary(src: &Path, dst: &Path) -> io::Result<bool> {
    let src_bytes = fs::read(src)?;
    if dst.exists() && fs::read(dst).ok().as_deref() == Some(src_bytes.as_slice()) {
        return Ok(false);
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = dst.with_extension("tmp");
    if let Err(err) = fs::write(&tmp_path, &src_bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, dst) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(true)
}

pub fn spawn_with_hash_mismatch_retry<T, E, FSpawn, FIsMismatch, FRefresh, FCleanup>(
    allow_retry: bool,
    mut spawn: FSpawn,
    is_hash_mismatch: FIsMismatch,
    refresh: FRefresh,
    on_persistent_mismatch: FCleanup,
) -> Result<T, E>
where
    FSpawn: FnMut() -> Result<T, E>,
    FIsMismatch: Fn(&E) -> bool,
    FRefresh: FnOnce() -> Result<(), E>,
    FCleanup: FnOnce(),
{
    let first_err = match spawn() {
        Ok(value) => return Ok(value),
        Err(err) => err,
    };
    if !is_hash_mismatch(&first_err) {
        return Err(first_err);
    }
    if !allow_retry {
        on_persistent_mismatch();
        return Err(first_err);
    }
    refresh()?;
    match spawn() {
        Ok(value) => Ok(value),
        Err(retry_err) => {
            if is_hash_mismatch(&retry_err) {
                on_persistent_mismatch();
            }
            Err(retry_err)
        }
    }
}
