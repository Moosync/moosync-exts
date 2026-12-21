use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use elf_align_lib::align_elf_16k_if_needed;
use soloist_binary_paths::{
    build_soloist_tag, cleanup_all_soloist_binaries, cleanup_soloist_binaries,
    find_soloist_binary, has_soloist_binary, install_soloist_binary, parse_changelog_version,
    resolve_soloist_bin_path, short_binary_hash, soloist_binary_filename,
    spawn_with_hash_mismatch_retry, sync_bundled_binary,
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
fn short_binary_hash_returns_sha1_hex_prefix() {
    assert_eq!(short_binary_hash(b"hello"), "aaf4c61d");
    assert_eq!(short_binary_hash(b""), "da39a3ee");
}

#[test]
fn install_soloist_binary_aligns_on_android_and_tags_by_hash() {
    let dir = temp_dir("install_android_aligned");
    let staged_path = dir.join(".soloist_extract");
    let legacy_path = dir.join("soloist_android_x86_64");
    let old_path = dir.join("soloist_v2.0.0_00000000");
    let raw = build_elf64(
        &[
            (PF_X | 4, 0x0200, 0x1000, 0x0200, 0x0200, 0x1000),
            (6, 0x0400, 0x2000, 0x0100, 0x0100, 0x1000),
        ],
        0x1000,
    );
    let expected = align_elf_16k_if_needed(&raw).expect("expected alignment");
    let expected_name = format!("soloist_aligned_v2.0.0_{}", short_binary_hash(&expected));
    fs::write(&staged_path, &raw).unwrap();
    fs::write(&legacy_path, b"legacy").unwrap();
    fs::write(&old_path, b"old").unwrap();

    let installed = install_soloist_binary(
        &dir,
        &staged_path,
        Some("v2.0.0"),
        true,
        align_elf_16k_if_needed,
    )
    .unwrap();

    assert_eq!(installed, dir.join(&expected_name));
    assert!(!staged_path.exists());
    assert!(!legacy_path.exists());
    assert!(!old_path.exists());
    assert_eq!(fs::read(&installed).unwrap(), expected);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_soloist_binary_keeps_unaligned_on_android_when_already_aligned() {
    let dir = temp_dir("install_android_already_aligned");
    let staged_path = dir.join(".soloist_extract");
    let legacy_path = dir.join("soloist_android_x86_64");
    let stale_aligned = dir.join("soloist_aligned_v2.0.0_deadbeef");
    let raw = build_elf64(&[(PF_X | 4, 0x4000, 0x4000, 0x100, 0x100, PAGE_16K)], 0x5000);
    let expected_name = format!("soloist_v2.0.0_{}", short_binary_hash(&raw));
    fs::write(&staged_path, &raw).unwrap();
    fs::write(&legacy_path, b"legacy").unwrap();
    fs::write(&stale_aligned, b"stale").unwrap();

    let installed = install_soloist_binary(
        &dir,
        &staged_path,
        Some("v2.0.0"),
        true,
        align_elf_16k_if_needed,
    )
    .unwrap();

    assert_eq!(installed, dir.join(&expected_name));
    assert!(!staged_path.exists());
    assert!(!legacy_path.exists());
    assert!(!stale_aligned.exists());
    assert_eq!(fs::read(&installed).unwrap(), raw);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_soloist_binary_skips_alignment_on_non_android() {
    let dir = temp_dir("install_non_android");
    let staged_path = dir.join(".soloist_extract");
    let raw = b"desktop-binary".to_vec();
    let expected_name = format!("soloist_v2.0.0_{}", short_binary_hash(&raw));
    let align_called = Cell::new(false);
    fs::write(&staged_path, &raw).unwrap();

    let installed = install_soloist_binary(&dir, &staged_path, Some("v2.0.0"), false, |_| {
        align_called.set(true);
        None
    })
    .unwrap();

    assert!(!align_called.get());
    assert_eq!(installed, dir.join(&expected_name));
    assert!(!staged_path.exists());
    assert_eq!(fs::read(&installed).unwrap(), raw);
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
fn build_soloist_tag_and_filenames() {
    assert_eq!(
        build_soloist_tag(Some("v2.0.0"), Some("aaf4c61d")),
        Some("v2.0.0_aaf4c61d".to_string())
    );
    assert_eq!(
        build_soloist_tag(Some("v2.0.0"), None),
        Some("v2.0.0".to_string())
    );
    assert_eq!(
        build_soloist_tag(None, Some("aaf4c61d")),
        Some("aaf4c61d".to_string())
    );
    assert_eq!(build_soloist_tag(None, None), None);
    assert_eq!(
        soloist_binary_filename(false, Some("v2.0.0_aaf4c61d")),
        "soloist_v2.0.0_aaf4c61d"
    );
    assert_eq!(
        soloist_binary_filename(true, Some("v2.0.0_aaf4c61d")),
        "soloist_aligned_v2.0.0_aaf4c61d"
    );
    assert_eq!(soloist_binary_filename(false, None), "soloist");
    assert_eq!(soloist_binary_filename(true, None), "soloist_aligned");
}

#[test]
fn find_soloist_binary_prefers_versioned_and_ignores_legacy() {
    let dir = temp_dir("find_versioned");
    fs::write(dir.join("aaudio_sink"), b"sink").unwrap();
    fs::write(dir.join("soloist"), b"legacy").unwrap();
    fs::write(dir.join("soloist_android_x86_64"), b"legacy_x86").unwrap();
    fs::write(dir.join("soloist_v2.0.0_aaaaaaaa"), b"old").unwrap();
    fs::write(dir.join("soloist_v2.0.0_bbbbbbbb"), b"new").unwrap();
    fs::write(dir.join("soloist_aligned_v2.0.0_bbbbbbbb"), b"aligned").unwrap();
    fs::write(dir.join("soloist_v2.0.0_cccccccc.tmp"), b"partial").unwrap();

    assert_eq!(
        find_soloist_binary(&dir, false),
        Some(dir.join("soloist_v2.0.0_bbbbbbbb"))
    );
    assert_eq!(
        find_soloist_binary(&dir, true),
        Some(dir.join("soloist_aligned_v2.0.0_bbbbbbbb"))
    );

    fs::remove_file(dir.join("soloist_aligned_v2.0.0_bbbbbbbb")).unwrap();
    assert_eq!(
        find_soloist_binary(&dir, true),
        Some(dir.join("soloist_v2.0.0_bbbbbbbb"))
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
    fs::write(dir.join("soloist_v2.0.0_aaf4c61d"), b"ver").unwrap();
    fs::write(dir.join("soloist_aligned_v2.0.0_aaf4c61d"), b"ver_aligned").unwrap();
    fs::write(dir.join("soloist_v2.0.0_aaf4c61d.tmp"), b"tmp").unwrap();
    fs::write(dir.join("aaudio_sink"), b"sink").unwrap();

    cleanup_all_soloist_binaries(&dir);

    assert!(!dir.join("soloist").exists());
    assert!(!dir.join("soloist_aligned").exists());
    assert!(!dir.join("soloist_android_x86_64").exists());
    assert!(!dir.join("soloist_v2.0.0_aaf4c61d").exists());
    assert!(!dir.join("soloist_aligned_v2.0.0_aaf4c61d").exists());
    assert!(!dir.join("soloist_v2.0.0_aaf4c61d.tmp").exists());
    assert!(dir.join("aaudio_sink").exists());
    let _ = fs::remove_dir_all(&dir);
}
