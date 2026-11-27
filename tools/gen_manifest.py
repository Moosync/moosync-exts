import argparse
import hashlib
import os
import subprocess
import sys
import tempfile
import zipfile

try:
    from core.types.protos import extensions_pb2
except ImportError:
    import extensions_pb2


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


def main():
    parser = argparse.ArgumentParser(description="Generate ExtensionRegistryManifest manifest.pb")
    parser.add_argument("--out", required=True, help="Output manifest.pb path")
    parser.add_argument("--signing-key", default="", help="Optional OpenPGP private key to export public_key")
    parser.add_argument("--public-key", default="", help="Optional OpenPGP public key file")
    parser.add_argument("extensions", nargs="+", help="Input .msxt files")
    args = parser.parse_args()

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

    grouped_manifests = {}
    seen_builds = {}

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
                msxt_url = os.path.basename(msxt_path)

                if pkg_name not in grouped_manifests:
                    entry = extensions_pb2.ExtensionManifest()
                    entry.CopyFrom(pb_manifest)
                    del entry.builds[:]
                    grouped_manifests[pkg_name] = entry
                    seen_builds[pkg_name] = set()

                entry = grouped_manifests[pkg_name]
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

    for pkg_name in sorted(grouped_manifests):
        registry_manifest.extensions.append(grouped_manifests[pkg_name])

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "wb") as f:
        f.write(registry_manifest.SerializeToString())
    print(f"Binary manifest successfully written to {args.out}")


if __name__ == "__main__":
    main()
