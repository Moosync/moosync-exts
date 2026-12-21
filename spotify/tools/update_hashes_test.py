import struct
import unittest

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

    def test_update_binary_blocks_and_bump_patch_version(self) -> None:
        build_text = """
_SOLOIST_BIN = {
    "path": "{DATA_DIR}/bin/soloist",
    "sha256": "old0",
    "sha512": "old0",
    "md5": "old0",
}
_SOLOIST_X86_64_ALIGNED_BIN = {
    "path": "{DATA_DIR}/bin/soloist_aligned",
    "sha256": "old1",
    "sha512": "old1",
    "md5": "old1",
}
_SOLOIST_ARM64_BIN = {
    "path": "{DATA_DIR}/bin/soloist",
    "sha256": "old2",
    "sha512": "old2",
    "md5": "old2",
}
_SOLOIST_ARM64_ALIGNED_BIN = {
    "path": "{DATA_DIR}/bin/soloist_aligned",
    "sha256": "old3",
    "sha512": "old3",
    "md5": "old3",
}
version = "0.1.2",
"""

        updated = build_text
        for idx, name in enumerate(update_hashes.SOLOIST_BINARIES):
            updated = update_hashes.update_binary_block(
                updated,
                name,
                {
                    "sha256": f"s256_{idx}",
                    "sha512": f"s512_{idx}",
                    "md5": f"md5_{idx}",
                },
            )
        updated = update_hashes.bump_patch_version(updated)

        for idx in range(4):
            self.assertIn(f'"sha256": "s256_{idx}"', updated)
            self.assertIn(f'"sha512": "s512_{idx}"', updated)
            self.assertIn(f'"md5": "md5_{idx}"', updated)
        self.assertIn('version = "0.1.3",', updated)

    def test_parse_changelog_version_and_http_date(self) -> None:
        changelog = "# Soloist Changelog\n\n## Release v2.0.0\n\n## Release v1.4.0\n"
        self.assertEqual(update_hashes.parse_changelog_version(changelog), "v2.0.0")
        self.assertIsNone(update_hashes.parse_changelog_version("# Empty\n"))
        self.assertEqual(
            update_hashes.parse_http_date_ymd("Mon, 21 Dec 2026 00:37:26 GMT"),
            "2026-12-21",
        )
        self.assertIsNone(update_hashes.parse_http_date_ymd("invalid"))
        self.assertEqual(
            update_hashes.build_soloist_tag("v2.0.0", "2026-12-21"),
            "v2.0.0_2026-12-21",
        )
        self.assertEqual(
            update_hashes.soloist_binary_filename(False, "v2.0.0_2026-12-21"),
            "soloist_v2.0.0_2026-12-21",
        )
        self.assertEqual(
            update_hashes.soloist_binary_filename(True, "v2.0.0_2026-12-21"),
            "soloist_aligned_v2.0.0_2026-12-21",
        )

    def test_upsert_versioned_binary_block_preserves_history_and_prunes(self) -> None:
        build_text = """_SOLOIST_X86_64_BINS = {
    "soloist_v2.0.0_2026-12-20": {
        "path": "{DATA_DIR}/bin/soloist_v2.0.0_2026-12-20",
        "sha256": "h20",
        "sha512": "s20",
        "md5": "m20",
        "justification": "Spotify Soloist playback daemon (v2.0.0_2026-12-20)",
    },
}
"""
        h21 = {"sha256": "h21", "sha512": "s21", "md5": "m21"}
        with_two = update_hashes.upsert_versioned_binary_block(
            build_text,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_2026-12-21",
            h21,
            "Spotify Soloist playback daemon (v2.0.0_2026-12-21)",
            max_entries=2,
        )
        self.assertIn('"soloist_v2.0.0_2026-12-20"', with_two)
        self.assertIn('"soloist_v2.0.0_2026-12-21"', with_two)
        self.assertIn('"sha256": "h20"', with_two)
        self.assertIn('"sha256": "h21"', with_two)

        noop = update_hashes.upsert_versioned_binary_block(
            with_two,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_2026-12-21",
            h21,
            "Spotify Soloist playback daemon (v2.0.0_2026-12-21)",
            max_entries=2,
        )
        self.assertEqual(noop, with_two)

        h21_new = {"sha256": "h21b", "sha512": "s21b", "md5": "m21b"}
        replaced = update_hashes.upsert_versioned_binary_block(
            with_two,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_2026-12-21",
            h21_new,
            "Spotify Soloist playback daemon (v2.0.0_2026-12-21)",
            max_entries=2,
        )
        self.assertEqual(replaced.count('"soloist_v2.0.0_2026-12-21"'), 1)
        self.assertIn('"sha256": "h21b"', replaced)

        h22 = {"sha256": "h22", "sha512": "s22", "md5": "m22"}
        pruned = update_hashes.upsert_versioned_binary_block(
            replaced,
            "_SOLOIST_X86_64_BINS",
            "soloist_v2.0.0_2026-12-22",
            h22,
            "Spotify Soloist playback daemon (v2.0.0_2026-12-22)",
            max_entries=2,
        )
        self.assertNotIn('"soloist_v2.0.0_2026-12-20"', pruned)
        self.assertIn('"soloist_v2.0.0_2026-12-21"', pruned)
        self.assertIn('"soloist_v2.0.0_2026-12-22"', pruned)


if __name__ == "__main__":
    unittest.main()
