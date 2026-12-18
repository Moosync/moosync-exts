import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
import zipfile

try:
    from core.types.protos import extensions_pb2
except ImportError:
    import extensions_pb2

EPHEMERAL_ASSET_HOSTS = frozenset({
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
    "github-releases.githubusercontent.com",
})

ICON_EXTENSIONS = frozenset({".png", ".webp", ".jpg", ".jpeg"})


def is_http_url(url: str) -> bool:
    return url.startswith(("http://", "https://"))


def find_icon_member(names: list[str], icon_ref: str) -> str:
    if not icon_ref or is_http_url(icon_ref):
        return ""
    if icon_ref in names:
        return icon_ref
    base = os.path.basename(icon_ref)
    if base in names:
        return base
    return ""


def is_ephemeral_asset_url(url: str) -> bool:
    host = (urllib.parse.urlsplit(url).hostname or "").lower()
    return host in EPHEMERAL_ASSET_HOSTS


def has_ephemeral_asset_url(manifest: extensions_pb2.ExtensionManifest) -> bool:
    if manifest.icon and is_ephemeral_asset_url(manifest.icon):
        return True
    return any(build.url and is_ephemeral_asset_url(build.url) for build in manifest.builds)


def resolve_base_release_url(source: str, redirect_urls: list[str]) -> str:
    chosen = source
    for url in redirect_urls:
        if not is_ephemeral_asset_url(url):
            chosen = url
    parts = urllib.parse.urlsplit(chosen)
    clean_url = urllib.parse.urlunsplit((parts.scheme, parts.netloc, parts.path, "", ""))
    return clean_url.rsplit("/", 1)[0]


class _RecordingRedirectHandler(urllib.request.HTTPRedirectHandler):
    def __init__(self):
        self.redirect_urls: list[str] = []

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        self.redirect_urls.append(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def compute_sha256(file_path: str) -> str:
    h = hashlib.sha256()
    with open(file_path, "rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def export_public_key(signing_key_path: str) -> bytes:
    with tempfile.TemporaryDirectory(prefix="moosync_reg_gpg_") as gnupghome:
        os.chmod(gnupghome, 0o700)
        env = os.environ.copy()
        env["GNUPGHOME"] = gnupghome

        res = subprocess.run(
            ["gpg", "--batch", "--yes", "--import", signing_key_path],
            env=env,
            capture_output=True,
        )
        if res.returncode != 0:
            raise RuntimeError(f"gpg --import failed: {res.stderr.decode(errors='replace')}")

        exp = subprocess.run(
            ["gpg", "--batch", "--yes", "--armor", "--export"],
            env=env,
            capture_output=True,
        )
        if exp.returncode != 0 or not exp.stdout:
            raise RuntimeError(f"gpg --export failed: {exp.stderr.decode(errors='replace')}")
        return exp.stdout


def load_base_manifest(source: str, base_release_url: str) -> tuple[dict[str, extensions_pb2.ExtensionManifest], str]:
    if not source:
        return {}, ""

    raw_bytes = b""
    resolved_base_url = base_release_url.rstrip("/")

    if source.startswith(("http://", "https://")):
        try:
            redirect_handler = _RecordingRedirectHandler()
            opener = urllib.request.build_opener(redirect_handler)
            with opener.open(source, timeout=30) as resp:
                raw_bytes = resp.read()
                if not resolved_base_url:
                    resolved_base_url = resolve_base_release_url(
                        source,
                        redirect_handler.redirect_urls,
                    )
        except urllib.error.HTTPError as e:
            if e.code == 404:
                print(f"Base manifest not found at {source} (404); treating all extensions as new.")
                return {}, ""
            raise
    elif os.path.isfile(source):
        with open(source, "rb") as bmf:
            raw_bytes = bmf.read()
    else:
        return {}, ""

    base_manifest = extensions_pb2.ExtensionRegistryManifest.FromString(raw_bytes)
    entries: dict[str, extensions_pb2.ExtensionManifest] = {}
    for ext in base_manifest.extensions:
        entry = extensions_pb2.ExtensionManifest()
        entry.CopyFrom(ext)
        if resolved_base_url:
            if (
                entry.icon
                and not is_http_url(entry.icon)
                and entry.icon.startswith(f"{entry.package_name}-icon.")
            ):
                entry.icon = f"{resolved_base_url}/{entry.icon.lstrip('/')}"
            for build in entry.builds:
                if build.url and not is_http_url(build.url):
                    build.url = f"{resolved_base_url}/{build.url.lstrip('/')}"
        entries[entry.package_name] = entry
    return entries, resolved_base_url


def normalize_manifest_for_diff(manifest: extensions_pb2.ExtensionManifest) -> bytes:
    normalized = extensions_pb2.ExtensionManifest()
    normalized.CopyFrom(manifest)
    normalized.registry = ""
    if is_http_url(normalized.icon):
        normalized.icon = os.path.basename(urllib.parse.urlsplit(normalized.icon).path)
    build_keys = sorted((b.os or "", b.arch or "") for b in normalized.builds)
    del normalized.builds[:]
    for os_name, arch_name in build_keys:
        b = normalized.builds.add()
        b.os = os_name
        b.arch = arch_name
    return normalized.SerializeToString(deterministic=True)


def detect_changed_targets(workspace_dir: str, base_entries: dict[str, extensions_pb2.ExtensionManifest]) -> list[str]:
    res = subprocess.run(
        ["bazel", "query", 'kind("moosync_extension_package", deps(//:all, 4))', "--output=xml"],
        cwd=workspace_dir,
        capture_output=True,
        text=True,
    )
    if res.returncode != 0:
        raise RuntimeError(f"bazel query failed:\n{res.stderr}")

    root = ET.fromstring(res.stdout)
    changed_targets: list[str] = []
    seen_targets: set[str] = set()

    for rule in root.findall(".//rule[@class='moosync_extension_package']"):
        rule_name = rule.attrib.get("name", "")
        pkg_dir = rule_name.lstrip("/").split(":", 1)[0]
        attrs = {
            elem.attrib["name"]: elem.attrib.get("value", "")
            for elem in rule.findall("string")
            if "name" in elem.attrib
        }
        label_attrs = {
            elem.attrib["name"]: elem.attrib.get("value", "")
            for elem in rule.findall("label")
            if "name" in elem.attrib
        }
        pkg_name = attrs.get("package_name_val", "")
        version = attrs.get("version_val", "")
        has_icon = bool(attrs.get("icon_val") or label_attrs.get("icon_file"))
        target_name = attrs.get("generator_name") or pkg_dir
        target_label = f"//{pkg_dir}:{target_name}"

        if not pkg_dir or not pkg_name or target_label in seen_targets:
            continue

        prev = base_entries.get(pkg_name)
        if (
            prev is None
            or prev.version != version
            or has_ephemeral_asset_url(prev)
            or (has_icon and not is_http_url(prev.icon))
        ):
            seen_targets.add(target_label)
            changed_targets.append(target_label)

    return changed_targets


def main():
    parser = argparse.ArgumentParser(description="Generate ExtensionRegistryManifest manifest.pb")
    parser.add_argument("--out", default="", help="Output manifest.pb path")
    parser.add_argument("--signing-key", default="", help="Optional OpenPGP private key to export public_key")
    parser.add_argument("--public-key", default="", help="Optional OpenPGP public key file")
    parser.add_argument("--base-manifest", default="", help="Optional path or URL to previous manifest.pb")
    parser.add_argument("--base-release-url", default="", help="Base download URL for relative build URLs in --base-manifest")
    parser.add_argument("--release-url", default="", help="Base download URL for newly built .msxt files")
    parser.add_argument("--changed-dir", default="", help="Optional directory to copy only changed .msxt files into")
    parser.add_argument("--skip-if-unchanged", action="store_true", help="Do not write --out if no extensions changed")
    parser.add_argument("--detect-changed", action="store_true", help="Print changed Bazel extension targets before building")
    parser.add_argument("--workspace", default="", help="Workspace root directory for --detect-changed")
    parser.add_argument("extensions", nargs="*", help="Input .msxt files")
    args = parser.parse_args()

    base_entries, _ = load_base_manifest(args.base_manifest, args.base_release_url)

    if args.detect_changed:
        ws = args.workspace or os.environ.get("BUILD_WORKSPACE_DIRECTORY") or os.getcwd()
        print(" ".join(detect_changed_targets(ws, base_entries)))
        return

    if not args.out or not args.extensions:
        parser.error("--out and at least one .msxt file are required unless --detect-changed is set")

    registry_manifest = extensions_pb2.ExtensionRegistryManifest()
    registry_manifest.name = "Moosync Extensions"

    if args.public_key and os.path.isfile(args.public_key) and os.path.getsize(args.public_key) > 0:
        with open(args.public_key, "rb") as pkf:
            registry_manifest.public_key = pkf.read()
    elif args.signing_key and os.path.isfile(args.signing_key) and os.path.getsize(args.signing_key) > 0:
        registry_manifest.public_key = export_public_key(args.signing_key)
    else:
        env_key = os.environ.get("MOOSYNC_EXT_SIGNING_KEY", "").strip()
        if env_key:
            if os.path.isfile(env_key) and os.path.getsize(env_key) > 0:
                registry_manifest.public_key = export_public_key(env_key)
            else:
                with tempfile.NamedTemporaryFile("w", suffix=".asc", encoding="utf-8", delete=False) as tf:
                    tf.write(env_key)
                    if not env_key.endswith("\n"):
                        tf.write("\n")
                    tmp_key_path = tf.name
                try:
                    registry_manifest.public_key = export_public_key(tmp_key_path)
                finally:
                    os.unlink(tmp_key_path)

    grouped_manifests: dict[str, extensions_pb2.ExtensionManifest] = dict(base_entries)
    new_manifests: dict[str, extensions_pb2.ExtensionManifest] = {}
    new_msxt_paths: dict[str, list[str]] = {}
    new_icon_assets: dict[str, tuple[str, bytes]] = {}
    seen_builds: dict[str, set[tuple[str, str]]] = {}

    release_url = args.release_url.rstrip("/")

    for msxt_path in sorted(args.extensions):
        if not msxt_path.endswith(".msxt"):
            continue

        try:
            with zipfile.ZipFile(msxt_path, "r") as zf:
                if "manifest.pb" not in zf.namelist():
                    print(f"Warning: 'manifest.pb' missing in {msxt_path}", file=sys.stderr)
                    continue

                with zf.open("manifest.pb") as pf:
                    pb_manifest = extensions_pb2.ExtensionManifest.FromString(pf.read())

                pkg_name = pb_manifest.package_name or os.path.splitext(os.path.basename(msxt_path))[0]
                if not pb_manifest.display_name:
                    pb_manifest.display_name = pkg_name
                if not pb_manifest.version:
                    pb_manifest.version = "0.0.1"
                pb_manifest.registry = "Moosync Extensions"

                msxt_sha256 = compute_sha256(msxt_path)
                basename = os.path.basename(msxt_path)
                msxt_url = f"{release_url}/{basename}" if release_url else basename

                if pkg_name not in new_manifests:
                    entry = extensions_pb2.ExtensionManifest()
                    entry.CopyFrom(pb_manifest)
                    del entry.builds[:]
                    if pb_manifest.icon and not is_http_url(pb_manifest.icon):
                        icon_member = find_icon_member(zf.namelist(), pb_manifest.icon)
                        if icon_member:
                            ext = os.path.splitext(icon_member)[1].lower()
                            if ext in ICON_EXTENSIONS:
                                asset_name = f"{pkg_name}-icon{ext}"
                                new_icon_assets[pkg_name] = (asset_name, zf.read(icon_member))
                                entry.icon = f"{release_url}/{asset_name}" if release_url else asset_name
                            else:
                                print(
                                    f"Warning: unsupported icon format '{icon_member}' in {msxt_path}",
                                    file=sys.stderr,
                                )
                                entry.icon = ""
                        else:
                            entry.icon = ""
                    new_manifests[pkg_name] = entry
                    new_msxt_paths[pkg_name] = []
                    seen_builds[pkg_name] = set()

                new_msxt_paths[pkg_name].append(msxt_path)
                entry = new_manifests[pkg_name]
                source_builds = list(pb_manifest.builds) if pb_manifest.builds else [extensions_pb2.ExtensionBuild()]
                for src_build in source_builds:
                    build_key = (src_build.os or "", src_build.arch or "")
                    if build_key in seen_builds[pkg_name]:
                        continue
                    seen_builds[pkg_name].add(build_key)
                    dst_build = entry.builds.add()
                    dst_build.CopyFrom(src_build)
                    dst_build.url = msxt_url
                    dst_build.sha256 = msxt_sha256
        except Exception as e:
            print(f"Error processing {msxt_path}: {e}", file=sys.stderr)
            sys.exit(1)

    changed_packages: list[str] = []
    for pkg_name, new_entry in sorted(new_manifests.items()):
        prev_entry = base_entries.get(pkg_name)
        is_changed = (
            prev_entry is None
            or has_ephemeral_asset_url(prev_entry)
            or (bool(new_entry.icon) and not is_http_url(prev_entry.icon))
            or normalize_manifest_for_diff(new_entry) != normalize_manifest_for_diff(prev_entry)
        )
        if is_changed:
            changed_packages.append(pkg_name)
            grouped_manifests[pkg_name] = new_entry

    if args.changed_dir:
        os.makedirs(args.changed_dir, exist_ok=True)
        for pkg_name in changed_packages:
            for msxt_path in new_msxt_paths[pkg_name]:
                dest = os.path.join(args.changed_dir, os.path.basename(msxt_path))
                shutil.copy2(msxt_path, dest)
                print(f"Prepared changed asset {os.path.basename(msxt_path)}")
            if pkg_name in new_icon_assets:
                asset_name, icon_bytes = new_icon_assets[pkg_name]
                icon_dest = os.path.join(args.changed_dir, asset_name)
                with open(icon_dest, "wb") as icf:
                    icf.write(icon_bytes)
                print(f"Prepared changed icon {asset_name}")

    if args.skip_if_unchanged and not changed_packages:
        print("No extensions changed; skipping manifest output.")
        return

    for pkg_name in sorted(grouped_manifests):
        registry_manifest.extensions.append(grouped_manifests[pkg_name])

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "wb") as f:
        f.write(registry_manifest.SerializeToString())
    print(f"Binary manifest successfully written to {args.out} ({len(changed_packages)} changed extension(s))")


if __name__ == "__main__":
    main()
