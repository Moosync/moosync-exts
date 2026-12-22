#!/usr/bin/env python3
"""Fetch Jellyfin's official unfiltered OpenAPI schema and refresh Bazel file list."""

import argparse
import json
import pathlib
import urllib.request

SPEC_URL = "https://api.jellyfin.org/openapi/jellyfin-openapi-stable.json"


def write_minified_spec(spec: dict, out_path: pathlib.Path) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(
        json.dumps(spec, separators=(",", ":"), sort_keys=True),
        encoding="utf-8",
    )


def write_file_list(gen_dir: pathlib.Path, out_path: pathlib.Path) -> int:
    src_root = gen_dir / "src"
    if not src_root.is_dir():
        raise RuntimeError(f"Expected generated src directory at {src_root}")
    files = sorted(
        f"gen/{p.relative_to(gen_dir).as_posix()}"
        for p in src_root.rglob("*.rs")
    )
    lines = [
        '"""Generated list of Rust source files emitted by openapi-generator-cli."""',
        "",
        "OPENAPI_GENERATED_SRCS = [",
    ]
    for entry in files:
        lines.append(f'    "{entry}",')
    lines.append("]")
    lines.append("")
    out_path.write_text("\n".join(lines), encoding="utf-8")
    return len(files)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--input",
        type=pathlib.Path,
        help="Optional local path to jellyfin-openapi-stable.json",
    )
    parser.add_argument(
        "--output",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parent.parent
        / "openapi"
        / "jellyfin-openapi-stable.json",
        help="Output path for minified full OpenAPI JSON",
    )
    parser.add_argument(
        "--update-file-list",
        type=pathlib.Path,
        help="Optional openapi-generator output directory to refresh openapi_files.bzl",
    )
    parser.add_argument(
        "--file-list-output",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parent.parent / "openapi_files.bzl",
        help="Output path for openapi_files.bzl",
    )
    args = parser.parse_args()

    if args.input:
        spec = json.loads(args.input.read_bytes())
        write_minified_spec(spec, args.output)
        print(
            f"Wrote {args.output}: {len(spec.get('paths', {}))} paths, "
            f"{len(spec.get('components', {}).get('schemas', {}))} schemas, "
            f"{args.output.stat().st_size} bytes"
        )
    elif not args.update_file_list:
        req = urllib.request.Request(SPEC_URL, headers={"User-Agent": "moosync"})
        spec = json.loads(urllib.request.urlopen(req, timeout=30).read())
        write_minified_spec(spec, args.output)
        print(
            f"Wrote {args.output}: {len(spec.get('paths', {}))} paths, "
            f"{len(spec.get('components', {}).get('schemas', {}))} schemas, "
            f"{args.output.stat().st_size} bytes"
        )

    if args.update_file_list:
        count = write_file_list(args.update_file_list, args.file_list_output)
        print(f"Wrote {args.file_list_output}: {count} files")


if __name__ == "__main__":
    main()
