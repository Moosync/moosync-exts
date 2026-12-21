use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SOLOIST_BIN_PATH: &str = "/cache/bin/soloist";
pub const SOLOIST_ALIGNED_BIN_PATH: &str = "/cache/bin/soloist_aligned";
pub const LEGACY_SOLOIST_ANDROID_X86_64_BIN_PATH: &str = "/cache/bin/soloist_android_x86_64";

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
