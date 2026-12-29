"""Bazel tool to regenerate soloist binary hashes in spotify/BUILD."""

import argparse
import hashlib
import io
import os
import re
import subprocess
import tarfile
import tempfile
import urllib.request
import zipfile

SOLOIST_X86_64_URL = "https://soloist-builds.spotifycdn.com/soloist_release_x86_64.tar.gz"
SOLOIST_ARM64_URL = "https://soloist-builds.spotifycdn.com/soloist_release_arm64.tar.gz"
SOLOIST_ARM32_URL = "https://soloist-builds.spotifycdn.com/soloist_release_arm32.tar.gz"
SOLOIST_OSX_ARM64_URL = "https://soloist-builds.spotifycdn.com/soloist_release_osx_arm64.tar.gz"
SOLOIST_WINDOWS_X86_64_URL = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip"
MAX_HISTORY_ENTRIES = 7

BINARY_ALIASES = {
    "soloist": "_SOLOIST_X86_64_BINS",
    "_SOLOIST_X86_64_BINS": "_SOLOIST_X86_64_BINS",
    "soloist_x86_64_aligned": "_SOLOIST_X86_64_ALIGNED_BINS",
    "_SOLOIST_X86_64_ALIGNED_BINS": "_SOLOIST_X86_64_ALIGNED_BINS",
    "soloist_arm64": "_SOLOIST_ARM64_BINS",
    "_SOLOIST_ARM64_BINS": "_SOLOIST_ARM64_BINS",
    "soloist_arm64_aligned": "_SOLOIST_ARM64_ALIGNED_BINS",
    "_SOLOIST_ARM64_ALIGNED_BINS": "_SOLOIST_ARM64_ALIGNED_BINS",
    "soloist_arm32": "_SOLOIST_ARM32_BINS",
    "_SOLOIST_ARM32_BINS": "_SOLOIST_ARM32_BINS",
    "soloist_osx_arm64": "_SOLOIST_OSX_ARM64_BINS",
    "_SOLOIST_OSX_ARM64_BINS": "_SOLOIST_OSX_ARM64_BINS",
    "soloist_windows_x86_64": "_SOLOIST_WINDOWS_X86_64_BINS",
    "_SOLOIST_WINDOWS_X86_64_BINS": "_SOLOIST_WINDOWS_X86_64_BINS",
}

SOLOIST_VERSIONED_BINARIES = [
    "_SOLOIST_X86_64_BINS",
    "_SOLOIST_X86_64_ALIGNED_BINS",
    "_SOLOIST_ARM64_BINS",
    "_SOLOIST_ARM64_ALIGNED_BINS",
    "_SOLOIST_ARM32_BINS",
    "_SOLOIST_OSX_ARM64_BINS",
    "_SOLOIST_WINDOWS_X86_64_BINS",
]

ALIGNED_SOLOIST_BINARIES = {
    "_SOLOIST_X86_64_ALIGNED_BINS",
    "_SOLOIST_ARM64_ALIGNED_BINS",
}

JUSTIFICATION_TEMPLATES = {
    "_SOLOIST_X86_64_BINS": "Spotify Soloist playback daemon",
    "_SOLOIST_X86_64_ALIGNED_BINS": "16KB-aligned Spotify Soloist playback daemon for Android x86_64",
    "_SOLOIST_ARM64_BINS": "Spotify Soloist playback daemon for Android arm64",
    "_SOLOIST_ARM64_ALIGNED_BINS": "16KB-aligned Spotify Soloist playback daemon for Android arm64",
    "_SOLOIST_ARM32_BINS": "Spotify Soloist playback daemon for Linux arm32",
    "_SOLOIST_OSX_ARM64_BINS": "Spotify Soloist playback daemon for macOS arm64",
    "_SOLOIST_WINDOWS_X86_64_BINS": "Spotify Soloist playback daemon for Windows x86_64",
}


def resolve_elf_align_bin(path_arg: str | None) -> str:
    candidate = path_arg or os.environ.get("ELF_ALIGN_BIN")
    if not candidate:
        raise RuntimeError(
            "ELF align CLI binary not specified; pass --elf-align-bin or set ELF_ALIGN_BIN"
        )
    if os.path.isabs(candidate) and os.path.exists(candidate):
        return candidate
    if os.path.exists(candidate):
        return os.path.abspath(candidate)
    runfiles_dir = os.environ.get("RUNFILES_DIR")
    if runfiles_dir:
        runfiles_candidate = os.path.join(runfiles_dir, "_main", candidate)
        if os.path.exists(runfiles_candidate):
            return runfiles_candidate
    raise RuntimeError(f"ELF align CLI binary not found: {candidate}")


def align_elf_16k(raw: bytes, elf_align_bin: str) -> bytes:
    with tempfile.TemporaryDirectory() as tmpdir:
        in_path = os.path.join(tmpdir, "input.elf")
        out_path = os.path.join(tmpdir, "output.elf")
        with open(in_path, "wb") as f:
            f.write(raw)
        subprocess.run(
            [elf_align_bin, "--input", in_path, "--output", out_path],
            check=True,
        )
        with open(out_path, "rb") as f:
            return f.read()


def compute_hashes(data: bytes) -> dict[str, str]:
    return {
        "sha256": hashlib.sha256(data).hexdigest(),
        "sha512": hashlib.sha512(data).hexdigest(),
        "md5": hashlib.md5(data).hexdigest(),
    }


def bump_patch_version(build_text: str) -> str:
    pattern = re.compile(r'(version\s*=\s*")(\d+)\.(\d+)\.(\d+)(")')
    match = pattern.search(build_text)
    if not match:
        raise RuntimeError("Failed to find extension version in BUILD")
    major = int(match.group(2))
    minor = int(match.group(3))
    patch = int(match.group(4)) + 1
    new_version = f"{major}.{minor}.{patch}"
    return pattern.sub(rf'\g<1>{new_version}\g<5>', build_text, count=1)


def parse_changelog_version(changelog: str) -> str | None:
    for line in changelog.splitlines():
        stripped = line.strip()
        if stripped.startswith("## Release "):
            parts = stripped[len("## Release "):].split()
            if parts and re.fullmatch(r"[A-Za-z0-9.+\-]+", parts[0]):
                return parts[0]
    return None


def short_binary_hash(data: bytes) -> str:
    return hashlib.sha1(data).hexdigest()[:8]


def build_soloist_tag(version: str | None, content_hash: str | None) -> str | None:
    if version and content_hash:
        return f"{version}_{content_hash}"
    return version or content_hash or None


def soloist_binary_filename(aligned: bool, tag: str | None) -> str:
    prefix = "soloist_aligned" if aligned else "soloist"
    return f"{prefix}_{tag}" if tag else prefix


def _is_soloist_binary_entry(name: str) -> bool:
    return name in ("soloist", "soloist.exe") or name.endswith(("/soloist", "/soloist.exe"))


def _is_changelog_entry(name: str) -> bool:
    return name == "CHANGELOG.md" or name.endswith("/CHANGELOG.md")


def extract_soloist_release(
    archive_bytes: bytes,
    is_zip: bool,
    source_label: str = "archive",
) -> tuple[bytes, str | None]:
    binary_bytes: bytes | None = None
    changelog_text: str | None = None
    if is_zip:
        with zipfile.ZipFile(io.BytesIO(archive_bytes), mode="r") as zf:
            for name in zf.namelist():
                if name.endswith("/"):
                    continue
                if binary_bytes is None and _is_soloist_binary_entry(name):
                    binary_bytes = zf.read(name)
                elif changelog_text is None and _is_changelog_entry(name):
                    changelog_text = zf.read(name).decode("utf-8", errors="replace")
    else:
        with tarfile.open(fileobj=io.BytesIO(archive_bytes), mode="r:gz") as tf:
            for member in tf.getmembers():
                if not member.isfile():
                    continue
                if binary_bytes is None and (
                    member.name == "soloist" or member.name.endswith("/soloist")
                ):
                    fobj = tf.extractfile(member)
                    if fobj is not None:
                        binary_bytes = fobj.read()
                elif changelog_text is None and _is_changelog_entry(member.name):
                    fobj = tf.extractfile(member)
                    if fobj is not None:
                        changelog_text = fobj.read().decode("utf-8", errors="replace")
    if binary_bytes is None:
        raise RuntimeError(f"soloist binary not found in {source_label}")
    version = parse_changelog_version(changelog_text) if changelog_text else None
    return binary_bytes, version


def fetch_soloist_release(url: str) -> tuple[bytes, str | None]:
    with urllib.request.urlopen(url, timeout=60) as resp:
        archive_bytes = resp.read()
    return extract_soloist_release(archive_bytes, url.endswith(".zip"), url)


def _format_versioned_entries(entries: list[tuple[str, dict[str, str]]]) -> str:
    lines: list[str] = []
    for key, fields in entries:
        lines.append(f'    "{key}": {{')
        for field in ("path", "sha256", "sha512", "md5", "justification"):
            if field in fields:
                lines.append(f'        "{field}": "{fields[field]}",')
        lines.append("    },")
    return "\n".join(lines) + "\n"


def upsert_versioned_binary_block(
    build_text: str,
    dict_name: str,
    entry_key: str,
    hashes: dict[str, str],
    justification: str,
    max_entries: int = MAX_HISTORY_ENTRIES,
) -> str:
    block_pattern = re.compile(
        rf"({re.escape(dict_name)}\s*=\s*\{{)(?:\n(.*?)\n|\s*)(\}})",
        re.DOTALL,
    )
    match = block_pattern.search(build_text)
    if not match:
        raise RuntimeError(f"Failed to find versioned binary dict '{dict_name}' in BUILD")

    entry_pattern = re.compile(
        r'^\s*"([^"]+)"\s*:\s*\{\n(.*?)\n\s*\},',
        re.DOTALL | re.MULTILINE,
    )
    field_pattern = re.compile(r'"([^"]+)"\s*:\s*"([^"]*)"')
    entries: dict[str, dict[str, str]] = {}
    existing_body = match.group(2) or ""
    for entry_match in entry_pattern.finditer(existing_body):
        key = entry_match.group(1)
        entries[key] = dict(field_pattern.findall(entry_match.group(2)))

    new_fields = {
        "path": f"{{DATA_DIR}}/bin/{entry_key}",
        "sha256": hashes["sha256"],
        "sha512": hashes["sha512"],
        "md5": hashes["md5"],
        "justification": justification,
    }
    if entries.get(entry_key) == new_fields:
        return build_text

    entries.pop(entry_key, None)
    entries[entry_key] = new_fields
    sorted_items = list(entries.items())[-max_entries:]

    body = _format_versioned_entries(sorted_items)
    return build_text[: match.end(1)] + "\n" + body + build_text[match.start(3) :]


def resolve_targets(binaries: list[str] | None) -> set[str]:
    if not binaries:
        return set(SOLOIST_VERSIONED_BINARIES)
    targets: set[str] = set()
    for name in binaries:
        resolved = BINARY_ALIASES.get(name)
        if not resolved:
            valid = ", ".join(sorted(k for k in BINARY_ALIASES if not k.startswith("_")))
            raise RuntimeError(f"Unknown binary '{name}'. Valid choices: {valid}")
        targets.add(resolved)
    return targets


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        nargs="+",
        action="extend",
        help="Binary name(s) to update (soloist, soloist_x86_64_aligned, soloist_arm64, soloist_arm64_aligned, soloist_arm32, soloist_osx_arm64, soloist_windows_x86_64). Defaults to all soloist binaries.",
    )
    parser.add_argument(
        "--elf-align-bin",
        default=os.environ.get("ELF_ALIGN_BIN"),
        help="Path to the Rust elf_align_cli binary (defaults to $ELF_ALIGN_BIN)",
    )
    parser.add_argument("--url", default=SOLOIST_X86_64_URL, help="Soloist x86_64 release tar.gz URL")
    parser.add_argument("--arm64-url", default=SOLOIST_ARM64_URL, help="Soloist arm64 release tar.gz URL")
    parser.add_argument("--arm32-url", default=SOLOIST_ARM32_URL, help="Soloist arm32 release tar.gz URL")
    parser.add_argument("--osx-arm64-url", default=SOLOIST_OSX_ARM64_URL, help="Soloist macOS arm64 release tar.gz URL")
    parser.add_argument("--windows-x86-64-url", default=SOLOIST_WINDOWS_X86_64_URL, help="Soloist Windows x86_64 release zip URL")
    parser.add_argument("--build-file", help="Path to spotify/BUILD (defaults to $BUILD_WORKSPACE_DIRECTORY/spotify/BUILD)")
    parser.add_argument(
        "--bump-patch",
        action="store_true",
        help="Increment the extension patch version (X.Y.Z -> X.Y.(Z+1)) when any hash changes",
    )
    args = parser.parse_args()

    targets = resolve_targets(args.binary)

    build_path = args.build_file
    if not build_path:
        ws = os.environ.get("BUILD_WORKSPACE_DIRECTORY")
        if not ws:
            raise RuntimeError("Run this tool via `bazel run //spotify:update_hashes` or pass --build-file")
        build_path = os.path.join(ws, "spotify", "BUILD")

    elf_align_bin: str | None = None
    if targets & ALIGNED_SOLOIST_BINARIES:
        elf_align_bin = resolve_elf_align_bin(args.elf_align_bin)

    updates: dict[str, tuple[str, dict[str, str], str]] = {}

    arch_specs: list[tuple[str, str, str | None]] = [
        (args.url, "_SOLOIST_X86_64_BINS", "_SOLOIST_X86_64_ALIGNED_BINS"),
        (args.arm64_url, "_SOLOIST_ARM64_BINS", "_SOLOIST_ARM64_ALIGNED_BINS"),
        (args.arm32_url, "_SOLOIST_ARM32_BINS", None),
        (args.osx_arm64_url, "_SOLOIST_OSX_ARM64_BINS", None),
        (args.windows_x86_64_url, "_SOLOIST_WINDOWS_X86_64_BINS", None),
    ]
    for url, raw_key, aligned_key in arch_specs:
        if raw_key not in targets and (aligned_key is None or aligned_key not in targets):
            continue
        raw_bytes, version = fetch_soloist_release(url)
        if raw_key in targets:
            raw_tag = build_soloist_tag(version, short_binary_hash(raw_bytes))
            entry_key = soloist_binary_filename(False, raw_tag)
            suffix = f" ({raw_tag})" if raw_tag else ""
            updates[raw_key] = (
                entry_key,
                compute_hashes(raw_bytes),
                f"{JUSTIFICATION_TEMPLATES[raw_key]}{suffix}",
            )
        if aligned_key is not None and aligned_key in targets:
            assert elf_align_bin is not None
            aligned_bytes = align_elf_16k(raw_bytes, elf_align_bin)
            aligned_tag = build_soloist_tag(version, short_binary_hash(aligned_bytes))
            entry_key = soloist_binary_filename(True, aligned_tag)
            suffix = f" ({aligned_tag})" if aligned_tag else ""
            updates[aligned_key] = (
                entry_key,
                compute_hashes(aligned_bytes),
                f"{JUSTIFICATION_TEMPLATES[aligned_key]}{suffix}",
            )

    with open(build_path, "r", encoding="utf-8") as f:
        original_text = f.read()
    text = original_text
    for dict_name, (entry_key, hashes, justification) in updates.items():
        text = upsert_versioned_binary_block(text, dict_name, entry_key, hashes, justification)
    hashes_changed = text != original_text
    if args.bump_patch and hashes_changed:
        text = bump_patch_version(text)
    if text != original_text:
        with open(build_path, "w", encoding="utf-8") as f:
            f.write(text)

    for dict_name, (entry_key, hashes, _) in updates.items():
        print(f"{dict_name}[{entry_key}]: sha256={hashes['sha256']}")


if __name__ == "__main__":
    main()
