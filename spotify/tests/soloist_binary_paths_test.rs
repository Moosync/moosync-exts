use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use elf_align_lib::align_elf_16k_if_needed;
use soloist_binary_paths::{
    build_soloist_tag, cleanup_all_soloist_binaries, cleanup_soloist_binaries,
    finalize_android_soloist_binary, find_soloist_binary, has_soloist_binary,
    parse_changelog_version, parse_http_date_ymd, resolve_soloist_bin_path,
    soloist_binary_filename, spawn_with_hash_mismatch_retry, sync_bundled_binary,
};

const PAGE_16K: u64 = 0x4000;
const PT_LOAD: u32 = 1;
const PF_X: u32 = 1;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "soloist_binary_paths_test_{label}_{}_{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_u16(buf: &mut [u8], off: usize, val: u16) {
    buf[off..off + 2].copy_from_slice(&val.to_le_bytes());
}

fn write_u32(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

fn write_u64(buf: &mut [u8], off: usize, val: u64) {
    buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
}

fn build_elf64(loads: &[(u32, u64, u64, u64, u64, u64)], size: usize) -> Vec<u8> {
    let mut buf = vec![0u8; size];
    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 2;
    buf[5] = 1;
    buf[6] = 1;
    write_u16(&mut buf, 16, 3);
    write_u16(&mut buf, 18, 62);
    write_u32(&mut buf, 20, 1);
    write_u64(&mut buf, 32, 64);
    write_u16(&mut buf, 52, 64);
    write_u16(&mut buf, 54, 56);
    write_u16(&mut buf, 56, loads.len() as u16);

    for (idx, &(flags, offset, vaddr, filesz, memsz, align)) in loads.iter().enumerate() {
        let off = 64 + idx * 56;
        write_u32(&mut buf, off, PT_LOAD);
        write_u32(&mut buf, off + 4, flags);
        write_u64(&mut buf, off + 8, offset);
        write_u64(&mut buf, off + 16, vaddr);
        write_u64(&mut buf, off + 24, vaddr);
        write_u64(&mut buf, off + 32, filesz);
        write_u64(&mut buf, off + 40, memsz);
        write_u64(&mut buf, off + 48, align);
    }
    buf
}

#[test]
fn finalize_writes_aligned_binary_when_alignment_needed() {
    let dir = temp_dir("needs_align");
    let bin_path = dir.join("soloist");
    let aligned_path = dir.join("soloist_aligned");
    let legacy_path = dir.join("soloist_android_x86_64");
    let raw = build_elf64(
        &[
            (PF_X | 4, 0x0200, 0x1000, 0x0200, 0x0200, 0x1000),
            (6, 0x0400, 0x2000, 0x0100, 0x0100, 0x1000),
        ],
        0x1000,
    );
    let expected = align_elf_16k_if_needed(&raw).expect("expected alignment");
    fs::write(&bin_path, &raw).unwrap();
    fs::write(&legacy_path, b"legacy").unwrap();

    let chosen = finalize_android_soloist_binary(
        &bin_path,
        &aligned_path,
        &legacy_path,
        align_elf_16k_if_needed,
    )
    .unwrap();

    assert_eq!(chosen, aligned_path);
    assert!(!bin_path.exists());
    assert!(!legacy_path.exists());
    assert!(aligned_path.exists());
    assert_eq!(fs::read(&aligned_path).unwrap(), expected);
    assert!(has_soloist_binary(true, &bin_path, &aligned_path));
    assert_eq!(
        resolve_soloist_bin_path(true, &bin_path, &aligned_path),
        aligned_path.as_path()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn finalize_keeps_unaligned_binary_when_already_aligned() {
    let dir = temp_dir("already_aligned");
    let bin_path = dir.join("soloist");
    let aligned_path = dir.join("soloist_aligned");
    let legacy_path = dir.join("soloist_android_x86_64");
    let raw = build_elf64(&[(PF_X | 4, 0x4000, 0x4000, 0x100, 0x100, PAGE_16K)], 0x5000);
    fs::write(&bin_path, &raw).unwrap();
    fs::write(&aligned_path, b"stale").unwrap();
    fs::write(&legacy_path, b"legacy").unwrap();

    let chosen = finalize_android_soloist_binary(
        &bin_path,
        &aligned_path,
        &legacy_path,
        align_elf_16k_if_needed,
    )
    .unwrap();

    assert_eq!(chosen, bin_path);
    assert!(bin_path.exists());
    assert!(!aligned_path.exists());
    assert!(!legacy_path.exists());
    assert_eq!(fs::read(&bin_path).unwrap(), raw);
    assert!(has_soloist_binary(true, &bin_path, &aligned_path));
    assert_eq!(
        resolve_soloist_bin_path(true, &bin_path, &aligned_path),
        bin_path.as_path()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn non_android_always_uses_bin_path() {
    let dir = temp_dir("non_android");
    let bin_path = dir.join("soloist");
    let aligned_path = dir.join("soloist_aligned");
    fs::write(&aligned_path, b"aligned").unwrap();

    assert!(!has_soloist_binary(false, &bin_path, &aligned_path));
    assert_eq!(
        resolve_soloist_bin_path(false, &bin_path, &aligned_path),
        bin_path.as_path()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cleanup_removes_all_soloist_binary_paths() {
    let dir = temp_dir("cleanup");
    let bin_path = dir.join("soloist");
    let aligned_path = dir.join("soloist_aligned");
    let legacy_path = dir.join("soloist_android_x86_64");
    fs::write(&bin_path, b"raw").unwrap();
    fs::write(&aligned_path, b"aligned").unwrap();
    fs::write(&legacy_path, b"legacy").unwrap();

    cleanup_soloist_binaries(&bin_path, &aligned_path, &legacy_path);

    assert!(!bin_path.exists());
    assert!(!aligned_path.exists());
    assert!(!legacy_path.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sync_bundled_binary_writes_when_missing_and_updates_when_stale() {
    let dir = temp_dir("sync_bundled");
    let src = dir.join("src_bin");
    let dst = dir.join("nested").join("dst_bin");
    fs::write(&src, b"v1").unwrap();

    let first = sync_bundled_binary(&src, &dst).unwrap();
    let second = sync_bundled_binary(&src, &dst).unwrap();
    fs::write(&src, b"v2").unwrap();
    let third = sync_bundled_binary(&src, &dst).unwrap();

    assert!(first);
    assert!(!second);
    assert!(third);
    assert_eq!(fs::read(&dst).unwrap(), b"v2");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn spawn_with_hash_mismatch_retry_refreshes_and_retries_once() {
    let spawn_calls = Cell::new(0usize);
    let refresh_calls = Cell::new(0usize);
    let cleanup_calls = Cell::new(0usize);

    let result = spawn_with_hash_mismatch_retry(
        true,
        || {
            let count = spawn_calls.get() + 1;
            spawn_calls.set(count);
            if count == 1 {
                Err("Binary hash old is not declared in manifest permissions")
            } else {
                Ok("spawned")
            }
        },
        |err| err.contains("Binary hash"),
        || {
            refresh_calls.set(refresh_calls.get() + 1);
            Ok(())
        },
        || {
            cleanup_calls.set(cleanup_calls.get() + 1);
        },
    );

    assert_eq!(result, Ok("spawned"));
    assert_eq!(spawn_calls.get(), 2);
    assert_eq!(refresh_calls.get(), 1);
    assert_eq!(cleanup_calls.get(), 0);
}

#[test]
fn spawn_with_hash_mismatch_retry_does_not_retry_non_hash_error() {
    let spawn_calls = Cell::new(0usize);
    let refresh_calls = Cell::new(0usize);
    let cleanup_calls = Cell::new(0usize);

    let result: Result<&str, &str> = spawn_with_hash_mismatch_retry(
        true,
        || {
            spawn_calls.set(spawn_calls.get() + 1);
            Err("permission denied")
        },
        |err| err.contains("Binary hash"),
        || {
            refresh_calls.set(refresh_calls.get() + 1);
            Ok(())
        },
        || {
            cleanup_calls.set(cleanup_calls.get() + 1);
        },
    );

    assert_eq!(result, Err("permission denied"));
    assert_eq!(spawn_calls.get(), 1);
    assert_eq!(refresh_calls.get(), 0);
    assert_eq!(cleanup_calls.get(), 0);
}

#[test]
fn spawn_with_hash_mismatch_retry_returns_error_if_second_attempt_also_mismatches() {
    let spawn_calls = Cell::new(0usize);
    let refresh_calls = Cell::new(0usize);
    let cleanup_calls = Cell::new(0usize);

    let result: Result<&str, &str> = spawn_with_hash_mismatch_retry(
        true,
        || {
            let count = spawn_calls.get() + 1;
            spawn_calls.set(count);
            if count == 1 {
                Err("Binary hash first is not declared in manifest permissions")
            } else {
                Err("Binary hash second is not declared in manifest permissions")
            }
        },
        |err| err.contains("Binary hash"),
        || {
            refresh_calls.set(refresh_calls.get() + 1);
            Ok(())
        },
        || {
            cleanup_calls.set(cleanup_calls.get() + 1);
        },
    );

    assert_eq!(
        result,
        Err("Binary hash second is not declared in manifest permissions")
    );
    assert_eq!(spawn_calls.get(), 2);
    assert_eq!(refresh_calls.get(), 1);
    assert_eq!(cleanup_calls.get(), 1);
}

#[test]
fn spawn_with_hash_mismatch_retry_skips_refresh_when_freshly_downloaded() {
    let spawn_calls = Cell::new(0usize);
    let refresh_calls = Cell::new(0usize);
    let cleanup_calls = Cell::new(0usize);

    let result: Result<&str, &str> = spawn_with_hash_mismatch_retry(
        false,
        || {
            spawn_calls.set(spawn_calls.get() + 1);
            Err("Binary hash new is not declared in manifest permissions")
        },
        |err| err.contains("Binary hash"),
        || {
            refresh_calls.set(refresh_calls.get() + 1);
            Ok(())
        },
        || {
            cleanup_calls.set(cleanup_calls.get() + 1);
        },
    );

    assert_eq!(
        result,
        Err("Binary hash new is not declared in manifest permissions")
    );
    assert_eq!(spawn_calls.get(), 1);
    assert_eq!(refresh_calls.get(), 0);
    assert_eq!(cleanup_calls.get(), 1);
}

#[test]
fn parse_changelog_version_extracts_first_release() {
    let changelog = "# Soloist Changelog\n\n## Release v2.0.0\n\n### [fix] Something\n\n## Release v1.4.0\n";

    assert_eq!(
        parse_changelog_version(changelog),
        Some("v2.0.0".to_string())
    );
    assert_eq!(parse_changelog_version("# No releases yet\n"), None);
}

#[test]
fn parse_http_date_ymd_parses_rfc2822_header() {
    assert_eq!(
        parse_http_date_ymd("Mon, 21 Dec 2026 00:37:26 GMT"),
        Some("2026-12-21".to_string())
    );
    assert_eq!(
        parse_http_date_ymd("Tue, 05 Jan 2027 14:22:00 GMT"),
        Some("2027-01-05".to_string())
    );
    assert_eq!(parse_http_date_ymd("not-a-date"), None);
}

#[test]
fn build_soloist_tag_and_filenames() {
    assert_eq!(
        build_soloist_tag(Some("v2.0.0"), Some("2026-12-21")),
        Some("v2.0.0_2026-12-21".to_string())
    );
    assert_eq!(
        build_soloist_tag(Some("v2.0.0"), None),
        Some("v2.0.0".to_string())
    );
    assert_eq!(
        build_soloist_tag(None, Some("2026-12-21")),
        Some("2026-12-21".to_string())
    );
    assert_eq!(build_soloist_tag(None, None), None);
    assert_eq!(
        soloist_binary_filename(false, Some("v2.0.0_2026-12-21")),
        "soloist_v2.0.0_2026-12-21"
    );
    assert_eq!(
        soloist_binary_filename(true, Some("v2.0.0_2026-12-21")),
        "soloist_aligned_v2.0.0_2026-12-21"
    );
    assert_eq!(soloist_binary_filename(false, None), "soloist");
    assert_eq!(soloist_binary_filename(true, None), "soloist_aligned");
}

#[test]
fn find_soloist_binary_prefers_newest_versioned_and_ignores_legacy() {
    let dir = temp_dir("find_versioned");
    fs::write(dir.join("aaudio_sink"), b"sink").unwrap();
    fs::write(dir.join("soloist"), b"legacy").unwrap();
    fs::write(dir.join("soloist_android_x86_64"), b"legacy_x86").unwrap();
    fs::write(dir.join("soloist_v2.0.0_2026-12-20"), b"old").unwrap();
    fs::write(dir.join("soloist_v2.0.0_2026-12-21"), b"new").unwrap();
    fs::write(dir.join("soloist_aligned_v2.0.0_2026-12-21"), b"aligned").unwrap();
    fs::write(dir.join("soloist_v2.0.0_2026-12-22.tmp"), b"partial").unwrap();

    assert_eq!(
        find_soloist_binary(&dir, false),
        Some(dir.join("soloist_v2.0.0_2026-12-21"))
    );
    assert_eq!(
        find_soloist_binary(&dir, true),
        Some(dir.join("soloist_aligned_v2.0.0_2026-12-21"))
    );

    fs::remove_file(dir.join("soloist_aligned_v2.0.0_2026-12-21")).unwrap();
    assert_eq!(
        find_soloist_binary(&dir, true),
        Some(dir.join("soloist_v2.0.0_2026-12-21"))
    );

    let legacy_only = temp_dir("legacy_only");
    fs::write(legacy_only.join("soloist"), b"legacy").unwrap();
    assert_eq!(find_soloist_binary(&legacy_only, false), None);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&legacy_only);
}

#[test]
fn cleanup_all_soloist_binaries_removes_versioned_and_legacy_but_keeps_aaudio_sink() {
    let dir = temp_dir("cleanup_all");
    fs::write(dir.join("soloist"), b"legacy").unwrap();
    fs::write(dir.join("soloist_aligned"), b"legacy_aligned").unwrap();
    fs::write(dir.join("soloist_android_x86_64"), b"legacy_x86").unwrap();
    fs::write(dir.join("soloist_v2.0.0_2026-12-21"), b"ver").unwrap();
    fs::write(dir.join("soloist_aligned_v2.0.0_2026-12-21"), b"ver_aligned").unwrap();
    fs::write(dir.join("soloist_v2.0.0_2026-12-21.tmp"), b"tmp").unwrap();
    fs::write(dir.join("aaudio_sink"), b"sink").unwrap();

    cleanup_all_soloist_binaries(&dir);

    assert!(!dir.join("soloist").exists());
    assert!(!dir.join("soloist_aligned").exists());
    assert!(!dir.join("soloist_android_x86_64").exists());
    assert!(!dir.join("soloist_v2.0.0_2026-12-21").exists());
    assert!(!dir.join("soloist_aligned_v2.0.0_2026-12-21").exists());
    assert!(!dir.join("soloist_v2.0.0_2026-12-21.tmp").exists());
    assert!(dir.join("aaudio_sink").exists());
    let _ = fs::remove_dir_all(&dir);
}
