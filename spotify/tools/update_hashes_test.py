import io
import struct
import tarfile
import unittest
import zipfile

try:
    from spotify.tools import update_hashes
except ImportError:
    import update_hashes

PAGE_16K = 0x4000
PT_LOAD = 1
PF_X = 1
PF_W = 2
PF_R = 4


def _build_elf64(loads: list[tuple[int, int, int, int, int, int]], size: int) -> bytes:
    buf = bytearray(size)
    buf[0:4] = b"\x7fELF"
    buf[4] = 2
    buf[5] = 1
    buf[6] = 1
    struct.pack_into("<H", buf, 16, 3)
    struct.pack_into("<H", buf, 18, 62)
    struct.pack_into("<I", buf, 20, 1)
    struct.pack_into("<Q", buf, 32, 64)
    struct.pack_into("<H", buf, 52, 64)
    struct.pack_into("<H", buf, 54, 56)
    struct.pack_into("<H", buf, 56, len(loads))
    for idx, (flags, offset, vaddr, filesz, memsz, align) in enumerate(loads):
        off = 64 + idx * 56
        struct.pack_into("<IIQQQQQQ", buf, off, PT_LOAD, flags, offset, vaddr, vaddr, filesz, memsz, align)
    return bytes(buf)


def _read_phdr(data: bytes, idx: int) -> tuple[int, int, int, int, int, int, int, int]:
    return struct.unpack_from("<IIQQQQQQ", data, 64 + idx * 56)


class UpdateHashesTest(unittest.TestCase):
    def test_align_elf_16k_unaligned_propagates_pf_x_to_rw(self) -> None:
        elf_align_bin = update_hashes.resolve_elf_align_bin(None)
        raw = _build_elf64(
            [
                (PF_R | PF_X, 0x1000, 0x1000, 0x0400, 0x0400, 0x1000),
                (PF_R | PF_W, 0x2000, 0x2000, 0x0200, 0x0200, 0x1000),
            ],
            0x3000,
        )

        aligned = update_hashes.align_elf_16k(raw, elf_align_bin)

        self.assertNotEqual(aligned, raw)
        exec_phdr = _read_phdr(aligned, 0)
        rw_phdr = _read_phdr(aligned, 1)
        self.assertEqual(exec_phdr[2] % PAGE_16K, exec_phdr[3] % PAGE_16K)
        self.assertGreaterEqual(exec_phdr[7], PAGE_16K)
        self.assertEqual(rw_phdr[1], PF_R | PF_W | PF_X)

    def test_align_elf_16k_already_aligned_returns_raw(self) -> None:
        elf_align_bin = update_hashes.resolve_elf_align_bin(None)
        raw = _build_elf64(
            [(PF_R | PF_X, 0x4000, 0x4000, 0x0100, 0x0100, PAGE_16K)],
            0x5000,
        )

        aligned = update_hashes.align_elf_16k(raw, elf_align_bin)

        self.assertEqual(aligned, raw)

    def test_bump_patch_version(self) -> None:
        build_text = '    version = "0.1.2",\n'
        updated = update_hashes.bump_patch_version(build_text)
        self.assertIn('version = "0.1.3",', updated)

    def test_parse_changelog_version_and_short_hash(self) -> None:
        changelog = "# Soloist Changelog\n\n## Release v2.0.0\n\n## Release v1.4.0\n"
        self.assertEqual(update_hashes.parse_changelog_version(changelog), "v2.0.0")
        self.assertIsNone(update_hashes.parse_changelog_version("# Empty\n"))
        self.assertEqual(update_hashes.short_binary_hash(b"hello"), "aaf4c61d")
        self.assertEqual(update_hashes.short_binary_hash(b""), "da39a3ee")
        self.assertEqual(
            update_hashes.build_soloist_tag("v2.0.0", "aaf4c61d"),
            "v2.0.0_aaf4c61d",
        )
        self.assertEqual(
            update_hashes.soloist_binary_filename(False, "v2.0.0_aaf4c61d"),
            "soloist_v2.0.0_aaf4c61d",
        )
        self.assertEqual(
            update_hashes.soloist_binary_filename(True, "v2.0.0_aaf4c61d"),
            "soloist_aligned_v2.0.0_aaf4c61d",
        )

    def test_upsert_versioned_binary_block_preserves_history_and_prunes(self) -> None:
        empty_text = "_SOLOIST_X86_64_BINS = {}\n"
        h_a = {"sha256": "ha", "sha512": "sa", "md5": "ma"}
        with_one = update_hashes.upsert_versioned_binary_block(
            empty_text,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_aaaaaaaa",
            h_a,
            "Spotify Soloist playback daemon (v2.0.0_aaaaaaaa)",
            max_entries=2,
        )
        self.assertIn('"soloist_v2.0.0_aaaaaaaa"', with_one)
        self.assertIn('"sha256": "ha"', with_one)

        h_b = {"sha256": "hb", "sha512": "sb", "md5": "mb"}
        with_two = update_hashes.upsert_versioned_binary_block(
            with_one,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_bbbbbbbb",
            h_b,
            "Spotify Soloist playback daemon (v2.0.0_bbbbbbbb)",
            max_entries=2,
        )
        self.assertIn('"soloist_v2.0.0_aaaaaaaa"', with_two)
        self.assertIn('"soloist_v2.0.0_bbbbbbbb"', with_two)

        noop = update_hashes.upsert_versioned_binary_block(
            with_two,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_bbbbbbbb",
            h_b,
            "Spotify Soloist playback daemon (v2.0.0_bbbbbbbb)",
            max_entries=2,
        )
        self.assertEqual(noop, with_two)

        h_a_new = {"sha256": "ha2", "sha512": "sa2", "md5": "ma2"}
        replaced = update_hashes.upsert_versioned_binary_block(
            with_two,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_aaaaaaaa",
            h_a_new,
            "Spotify Soloist playback daemon (v2.0.0_aaaaaaaa)",
            max_entries=2,
        )
        self.assertEqual(replaced.count('"soloist_v2.0.0_aaaaaaaa"'), 1)
        self.assertIn('"sha256": "ha2"', replaced)

        h_c = {"sha256": "hc", "sha512": "sc", "md5": "mc"}
        pruned = update_hashes.upsert_versioned_binary_block(
            replaced,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_cccccccc",
            h_c,
            "Spotify Soloist playback daemon (v2.0.0_cccccccc)",
            max_entries=2,
        )
        self.assertNotIn('"soloist_v2.0.0_bbbbbbbb"', pruned)
        self.assertIn('"soloist_v2.0.0_aaaaaaaa"', pruned)
        self.assertIn('"soloist_v2.0.0_cccccccc"', pruned)

    def test_extract_soloist_release_from_zip(self) -> None:
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, mode="w") as zf:
            zf.writestr("CHANGELOG.md", "# Soloist Changelog\n\n## Release v2.1.1\n")
            zf.writestr("soloist.exe", b"windows-soloist-bytes")

        binary_bytes, version = update_hashes.extract_soloist_release(
            buf.getvalue(),
            is_zip=True,
        )

        self.assertEqual(binary_bytes, b"windows-soloist-bytes")
        self.assertEqual(version, "v2.1.1")

    def test_extract_soloist_release_from_tar_gz(self) -> None:
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w:gz") as tf:
            changelog = b"# Soloist Changelog\n\n## Release v2.1.1\n"
            cl_info = tarfile.TarInfo("CHANGELOG.md")
            cl_info.size = len(changelog)
            tf.addfile(cl_info, io.BytesIO(changelog))
            binary = b"macos-soloist-bytes"
            bin_info = tarfile.TarInfo("soloist")
            bin_info.size = len(binary)
            tf.addfile(bin_info, io.BytesIO(binary))

        binary_bytes, version = update_hashes.extract_soloist_release(
            buf.getvalue(),
            is_zip=False,
        )

        self.assertEqual(binary_bytes, b"macos-soloist-bytes")
        self.assertEqual(version, "v2.1.1")

    def test_resolve_targets_includes_new_desktop_binaries(self) -> None:
        all_targets = update_hashes.resolve_targets(None)
        self.assertEqual(
            all_targets,
            {
                "_SOLOIST_X86_64_BINS",
                "_SOLOIST_X86_64_ALIGNED_BINS",
                "_SOLOIST_ARM64_BINS",
                "_SOLOIST_ARM64_ALIGNED_BINS",
                "_SOLOIST_ARM32_BINS",
                "_SOLOIST_OSX_ARM64_BINS",
                "_SOLOIST_WINDOWS_X86_64_BINS",
            },
        )
        self.assertEqual(
            update_hashes.resolve_targets(
                ["soloist_arm32", "soloist_osx_arm64", "soloist_windows_x86_64"]
            ),
            {
                "_SOLOIST_ARM32_BINS",
                "_SOLOIST_OSX_ARM64_BINS",
                "_SOLOIST_WINDOWS_X86_64_BINS",
            },
        )


if __name__ == "__main__":
    unittest.main()
