use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use elf_align_lib::align_elf_16k_if_needed;
use soloist_binary_paths::{
    cleanup_soloist_binaries, finalize_android_soloist_binary, has_soloist_binary,
    resolve_soloist_bin_path,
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
