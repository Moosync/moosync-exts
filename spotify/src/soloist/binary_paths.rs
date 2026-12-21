use std::fs;
use std::io;
use std::path::{Path, PathBuf};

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

fn month_number(abbrev: &str) -> Option<u32> {
    match abbrev.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

pub fn parse_http_date_ymd(header_value: &str) -> Option<String> {
    let trimmed = header_value.trim();
    let without_day = trimmed
        .split_once(',')
        .map(|(_, rest)| rest.trim())
        .unwrap_or(trimmed);
    let mut parts = without_day.split_whitespace();
    let day: u32 = parts.next()?.parse().ok()?;
    let month = month_number(parts.next()?)?;
    let year: u32 = parts.next()?.parse().ok()?;
    if !(1..=31).contains(&day) || !(1970..=9999).contains(&year) {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

pub fn build_soloist_tag(version: Option<&str>, build_date: Option<&str>) -> Option<String> {
    match (
        version.filter(|v| !v.is_empty()),
        build_date.filter(|d| !d.is_empty()),
    ) {
        (Some(ver), Some(date)) => Some(format!("{ver}_{date}")),
        (Some(ver), None) => Some(ver.to_string()),
        (None, Some(date)) => Some(date.to_string()),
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

fn extract_ymd_date(name: &str) -> Option<&str> {
    if name.len() < 10 {
        return None;
    }
    let tail = &name[name.len() - 10..];
    let bytes = tail.as_bytes();
    if bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(idx, b)| idx == 4 || idx == 7 || b.is_ascii_digit())
    {
        return Some(tail);
    }
    None
}

fn collect_versioned_candidates(bin_dir: &Path, aligned: bool) -> Vec<(Option<String>, String, PathBuf)> {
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
        let date_key = extract_ymd_date(name).map(str::to_string);
        candidates.push((date_key, name.to_string(), path));
    }
    candidates.sort_by(|a, b| (b.0.as_deref(), b.1.as_str()).cmp(&(a.0.as_deref(), a.1.as_str())));
    candidates
}

pub fn find_soloist_binary(bin_dir: &Path, is_android: bool) -> Option<PathBuf> {
    if is_android {
        if let Some((_, _, path)) = collect_versioned_candidates(bin_dir, true).into_iter().next() {
            return Some(path);
        }
    }
    collect_versioned_candidates(bin_dir, false)
        .into_iter()
        .next()
        .map(|(_, _, path)| path)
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

pub fn finalize_android_soloist_binary<F>(
    bin_path: &Path,
    aligned_path: &Path,
    legacy_path: &Path,
    align_fn: F,
) -> io::Result<PathBuf>
where
    F: FnOnce(&[u8]) -> Option<Vec<u8>>,
{
    let raw = fs::read(bin_path)?;
    remove_if_exists(legacy_path)?;

    if let Some(aligned) = align_fn(&raw) {
        let tmp_path = aligned_path.with_extension("tmp");
        if let Err(err) = fs::write(&tmp_path, aligned) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Err(err) = fs::rename(&tmp_path, aligned_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        remove_if_exists(bin_path)?;
        return Ok(aligned_path.to_path_buf());
    }

    remove_if_exists(aligned_path)?;
    Ok(bin_path.to_path_buf())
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
