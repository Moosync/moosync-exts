"""Bazel tool to regenerate soloist and aaudio_sink binary hashes in spotify/BUILD."""

import argparse
import hashlib
import io
import os
import re
import subprocess
import tarfile
import tempfile
import urllib.request

SOLOIST_X86_64_URL = "https://soloist-builds.spotifycdn.com/soloist_release_x86_64.tar.gz"
SOLOIST_ARM64_URL = "https://soloist-builds.spotifycdn.com/soloist_release_arm64.tar.gz"

BINARY_ALIASES = {
    "soloist": "_SOLOIST_BIN",
    "_SOLOIST_BIN": "_SOLOIST_BIN",
    "soloist_x86_64_aligned": "_SOLOIST_X86_64_ALIGNED_BIN",
    "soloist_android_x86_64": "_SOLOIST_X86_64_ALIGNED_BIN",
    "_SOLOIST_X86_64_ALIGNED_BIN": "_SOLOIST_X86_64_ALIGNED_BIN",
    "soloist_arm64": "_SOLOIST_ARM64_BIN",
    "_SOLOIST_ARM64_BIN": "_SOLOIST_ARM64_BIN",
    "soloist_arm64_aligned": "_SOLOIST_ARM64_ALIGNED_BIN",
    "_SOLOIST_ARM64_ALIGNED_BIN": "_SOLOIST_ARM64_ALIGNED_BIN",
    "aaudio_sink": "_AAUDIO_SINK_BIN",
    "_AAUDIO_SINK_BIN": "_AAUDIO_SINK_BIN",
    "aaudio_sink_arm64": "_AAUDIO_SINK_ARM64_BIN",
    "_AAUDIO_SINK_ARM64_BIN": "_AAUDIO_SINK_ARM64_BIN",
}

SOLOIST_BINARIES = [
    "_SOLOIST_BIN",
    "_SOLOIST_X86_64_ALIGNED_BIN",
    "_SOLOIST_ARM64_BIN",
    "_SOLOIST_ARM64_ALIGNED_BIN",
]

ALIGNED_SOLOIST_BINARIES = {
    "_SOLOIST_X86_64_ALIGNED_BIN",
    "_SOLOIST_ARM64_ALIGNED_BIN",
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


def fetch_soloist_binary(url: str) -> bytes:
    with urllib.request.urlopen(url, timeout=60) as resp:
        archive_bytes = resp.read()
    with tarfile.open(fileobj=io.BytesIO(archive_bytes), mode="r:gz") as tf:
        for member in tf.getmembers():
            if member.isfile() and (member.name == "soloist" or member.name.endswith("/soloist")):
                fobj = tf.extractfile(member)
                if fobj is not None:
                    return fobj.read()
    raise RuntimeError(f"soloist binary not found in {url}")


def update_binary_block(build_text: str, name: str, hashes: dict[str, str]) -> str:
    pattern = re.compile(
        rf'({re.escape(name)}\s*=\s*\{{.*?"sha256"\s*:\s*")[^"]*(".*?"sha512"\s*:\s*")[^"]*(".*?"md5"\s*:\s*")[^"]*(")',
        re.DOTALL,
    )
    updated, count = pattern.subn(
        rf'\g<1>{hashes["sha256"]}\g<2>{hashes["sha512"]}\g<3>{hashes["md5"]}\g<4>',
        build_text,
        count=1,
    )
    if count != 1:
        raise RuntimeError(f"Failed to update hash block for '{name}' in BUILD")
    return updated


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


def resolve_targets(binaries: list[str] | None) -> set[str]:
    if not binaries:
        return set(SOLOIST_BINARIES)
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
        help="Binary name(s) to update (soloist, soloist_x86_64_aligned, soloist_arm64, soloist_arm64_aligned, aaudio_sink, aaudio_sink_arm64). Defaults to all soloist binaries.",
    )
    parser.add_argument("--aaudio-sink", help="Path to built x86_64 aaudio_sink binary")
    parser.add_argument("--aaudio-sink-arm64", help="Path to built arm64 aaudio_sink binary")
    parser.add_argument(
        "--elf-align-bin",
        default=os.environ.get("ELF_ALIGN_BIN"),
        help="Path to the Rust elf_align_cli binary (defaults to $ELF_ALIGN_BIN)",
    )
    parser.add_argument("--url", default=SOLOIST_X86_64_URL, help="Soloist x86_64 release tar.gz URL")
    parser.add_argument("--arm64-url", default=SOLOIST_ARM64_URL, help="Soloist arm64 release tar.gz URL")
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

    updates: dict[str, dict[str, str]] = {}

    if "_SOLOIST_BIN" in targets or "_SOLOIST_X86_64_ALIGNED_BIN" in targets:
        soloist_x86_64_raw = fetch_soloist_binary(args.url)
        if "_SOLOIST_BIN" in targets:
            updates["_SOLOIST_BIN"] = compute_hashes(soloist_x86_64_raw)
        if "_SOLOIST_X86_64_ALIGNED_BIN" in targets:
            assert elf_align_bin is not None
            updates["_SOLOIST_X86_64_ALIGNED_BIN"] = compute_hashes(
                align_elf_16k(soloist_x86_64_raw, elf_align_bin)
            )

    if "_SOLOIST_ARM64_BIN" in targets or "_SOLOIST_ARM64_ALIGNED_BIN" in targets:
        soloist_arm64_raw = fetch_soloist_binary(args.arm64_url)
        if "_SOLOIST_ARM64_BIN" in targets:
            updates["_SOLOIST_ARM64_BIN"] = compute_hashes(soloist_arm64_raw)
        if "_SOLOIST_ARM64_ALIGNED_BIN" in targets:
            assert elf_align_bin is not None
            updates["_SOLOIST_ARM64_ALIGNED_BIN"] = compute_hashes(
                align_elf_16k(soloist_arm64_raw, elf_align_bin)
            )

    if "_AAUDIO_SINK_BIN" in targets:
        if not args.aaudio_sink:
            raise RuntimeError("--aaudio-sink is required when updating aaudio_sink")
        with open(args.aaudio_sink, "rb") as f:
            updates["_AAUDIO_SINK_BIN"] = compute_hashes(f.read())

    if "_AAUDIO_SINK_ARM64_BIN" in targets:
        if not args.aaudio_sink_arm64:
            raise RuntimeError("--aaudio-sink-arm64 is required when updating aaudio_sink_arm64")
        with open(args.aaudio_sink_arm64, "rb") as f:
            updates["_AAUDIO_SINK_ARM64_BIN"] = compute_hashes(f.read())

    with open(build_path, "r", encoding="utf-8") as f:
        original_text = f.read()
    text = original_text
    for name, hashes in updates.items():
        text = update_binary_block(text, name, hashes)
    hashes_changed = text != original_text
    if args.bump_patch and hashes_changed:
        text = bump_patch_version(text)
    if text != original_text:
        with open(build_path, "w", encoding="utf-8") as f:
            f.write(text)

    for name, hashes in updates.items():
        print(f"{name}: sha256={hashes['sha256']}")


if __name__ == "__main__":
    main()
