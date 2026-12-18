import http.server
import os
import subprocess
import sys
import tempfile
import threading
import unittest
import zipfile
from unittest.mock import patch

try:
    from core.types.protos import extensions_pb2
except ImportError:
    import extensions_pb2

try:
    from tools import gen_manifest
except ImportError:
    import gen_manifest


def make_manifest(pkg_name: str, version: str, url: str) -> extensions_pb2.ExtensionManifest:
    manifest = extensions_pb2.ExtensionManifest()
    manifest.package_name = pkg_name
    manifest.display_name = pkg_name
    manifest.version = version
    build = manifest.builds.add()
    build.url = url
    build.sha256 = "abc123"
    return manifest


class GenManifestTests(unittest.TestCase):
    def test_resolve_base_release_url_ignores_ephemeral_cdn_redirect(self):
        source = "https://github.com/Moosync/moosync-exts/releases/latest/download/manifest.pb"
        redirects = [
            "https://github.com/Moosync/moosync-exts/releases/download/release-abc/manifest.pb",
            "https://release-assets.githubusercontent.com/github-production-release-asset/479680723/uuid?jwt=123",
        ]

        resolved = gen_manifest.resolve_base_release_url(source, redirects)

        self.assertEqual(
            resolved,
            "https://github.com/Moosync/moosync-exts/releases/download/release-abc",
        )

    def test_load_base_manifest_preserves_permanent_release_url_on_redirect(self):
        registry = extensions_pb2.ExtensionRegistryManifest()
        registry.name = "Moosync Extensions"
        registry.extensions.append(
            make_manifest("app.moosync.lyrics", "1.0.0", "app.moosync.lyrics-universal.msxt")
        )
        payload = registry.SerializeToString()

        class RedirectHandler(http.server.BaseHTTPRequestHandler):
            def log_message(self, format, *args):
                return

            def do_GET(self):
                if self.path == "/releases/latest/download/manifest.pb":
                    self.send_response(302)
                    self.send_header(
                        "Location",
                        "/releases/download/release-123/manifest.pb",
                    )
                    self.end_headers()
                elif self.path == "/releases/download/release-123/manifest.pb":
                    self.send_response(302)
                    self.send_header(
                        "Location",
                        "/ephemeral-cdn/uuid/manifest.pb?jwt=secret",
                    )
                    self.end_headers()
                elif self.path.startswith("/ephemeral-cdn/"):
                    self.send_response(200)
                    self.send_header("Content-Length", str(len(payload)))
                    self.end_headers()
                    self.wfile.write(payload)
                else:
                    self.send_response(404)
                    self.end_headers()

        server = http.server.HTTPServer(("127.0.0.1", 0), RedirectHandler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            port = server.server_address[1]
            source_url = f"http://127.0.0.1:{port}/releases/latest/download/manifest.pb"

            with patch.object(
                gen_manifest,
                "EPHEMERAL_ASSET_HOSTS",
                frozenset({"127.0.0.1"}),
            ):
                entries, resolved_base_url = gen_manifest.load_base_manifest(source_url, "")
        finally:
            server.shutdown()
            server.server_close()

        self.assertEqual(
            resolved_base_url,
            f"http://127.0.0.1:{port}/releases/latest/download",
        )
        self.assertEqual(
            entries["app.moosync.lyrics"].builds[0].url,
            f"http://127.0.0.1:{port}/releases/latest/download/app.moosync.lyrics-universal.msxt",
        )

    def test_load_base_manifest_prefers_permanent_redirect_over_ephemeral_host(self):
        registry = extensions_pb2.ExtensionRegistryManifest()
        registry.name = "Moosync Extensions"
        registry.extensions.append(
            make_manifest("app.moosync.lyrics", "1.0.0", "app.moosync.lyrics-universal.msxt")
        )
        payload = registry.SerializeToString()

        class FakeResponse:
            def __init__(self, final_url: str, data: bytes):
                self._final_url = final_url
                self._data = data

            def read(self) -> bytes:
                return self._data

            def geturl(self) -> str:
                return self._final_url

            def __enter__(self):
                return self

            def __exit__(self, exc_type, exc, tb):
                return False

        class FakeOpener:
            def __init__(self, handler):
                self._handler = handler

            def open(self, source, timeout=30):
                self._handler.redirect_urls.extend([
                    "https://github.com/Moosync/moosync-exts/releases/download/release-999/manifest.pb",
                    "https://release-assets.githubusercontent.com/github-production-release-asset/479680723/manifest.pb?jwt=abc",
                ])
                return FakeResponse(
                    "https://release-assets.githubusercontent.com/github-production-release-asset/479680723/manifest.pb?jwt=abc",
                    payload,
                )

        with patch.object(
            gen_manifest.urllib.request,
            "build_opener",
            side_effect=lambda handler: FakeOpener(handler),
        ):
            entries, resolved_base_url = gen_manifest.load_base_manifest(
                "https://github.com/Moosync/moosync-exts/releases/latest/download/manifest.pb",
                "",
            )

        self.assertEqual(
            resolved_base_url,
            "https://github.com/Moosync/moosync-exts/releases/download/release-999",
        )
        self.assertEqual(
            entries["app.moosync.lyrics"].builds[0].url,
            "https://github.com/Moosync/moosync-exts/releases/download/release-999/app.moosync.lyrics-universal.msxt",
        )

    def test_has_ephemeral_asset_url_detects_corrupted_builds(self):
        broken = make_manifest(
            "app.moosync.lyrics",
            "1.0.0",
            "https://release-assets.githubusercontent.com/github-production-release-asset/479680723/app.moosync.lyrics-universal.msxt",
        )
        valid = make_manifest(
            "app.moosync.spotify",
            "1.0.0",
            "https://github.com/Moosync/moosync-exts/releases/download/release-abc/app.moosync.spotify-linux-x86_64.msxt",
        )

        self.assertTrue(gen_manifest.has_ephemeral_asset_url(broken))
        self.assertFalse(gen_manifest.has_ephemeral_asset_url(valid))

    def test_detect_changed_targets_rebuilds_ephemeral_urls(self):
        xml_output = """<?xml version="1.1" encoding="UTF-8" standalone="no"?>
<query version="2">
  <rule class="moosync_extension_package" name="//lyrics:lyrics_pkg">
    <string name="package_name_val" value="app.moosync.lyrics"/>
    <string name="version_val" value="1.0.0"/>
    <string name="generator_name" value="lyrics"/>
  </rule>
  <rule class="moosync_extension_package" name="//spotify:spotify_pkg">
    <string name="package_name_val" value="app.moosync.spotify"/>
    <string name="version_val" value="1.0.0"/>
    <string name="generator_name" value="spotify"/>
  </rule>
</query>
"""
        base_entries = {
            "app.moosync.lyrics": make_manifest(
                "app.moosync.lyrics",
                "1.0.0",
                "https://release-assets.githubusercontent.com/github-production-release-asset/479680723/app.moosync.lyrics-universal.msxt",
            ),
            "app.moosync.spotify": make_manifest(
                "app.moosync.spotify",
                "1.0.0",
                "https://github.com/Moosync/moosync-exts/releases/download/release-abc/app.moosync.spotify-linux-x86_64.msxt",
            ),
        }

        with patch.object(
            gen_manifest.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(
                args=["bazel"], returncode=0, stdout=xml_output, stderr=""
            ),
        ):
            changed = gen_manifest.detect_changed_targets("/workspace", base_entries)

        self.assertEqual(changed, ["//lyrics:lyrics"])

    def test_has_ephemeral_asset_url_detects_ephemeral_icon(self):
        broken = make_manifest(
            "app.moosync.lyrics",
            "1.0.0",
            "https://github.com/Moosync/moosync-exts/releases/download/release-abc/app.moosync.lyrics-universal.msxt",
        )
        broken.icon = "https://release-assets.githubusercontent.com/github-production-release-asset/479680723/app.moosync.lyrics-icon.png"

        self.assertTrue(gen_manifest.has_ephemeral_asset_url(broken))

    def test_detect_changed_targets_rebuilds_unhosted_icon_file(self):
        xml_output = """<?xml version="1.1" encoding="UTF-8" standalone="no"?>
<query version="2">
  <rule class="moosync_extension_package" name="//discord:discord_pkg">
    <string name="package_name_val" value="app.moosync.discord.rpc"/>
    <string name="version_val" value="0.0.2"/>
    <string name="generator_name" value="discord"/>
    <label name="icon_file" value="//discord:assets/icon.png"/>
  </rule>
  <rule class="moosync_extension_package" name="//koel:koel_pkg">
    <string name="package_name_val" value="app.moosync.koel"/>
    <string name="version_val" value="0.0.2"/>
    <string name="generator_name" value="koel"/>
    <label name="icon_file" value="//koel:assets/icon.png"/>
  </rule>
</query>
"""
        discord = make_manifest(
            "app.moosync.discord.rpc",
            "0.0.2",
            "https://github.com/Moosync/moosync-exts/releases/download/release-abc/app.moosync.discord.rpc-universal.msxt",
        )
        discord.icon = "assets/icon.png"
        koel = make_manifest(
            "app.moosync.koel",
            "0.0.2",
            "https://github.com/Moosync/moosync-exts/releases/download/release-abc/app.moosync.koel-universal.msxt",
        )
        koel.icon = "https://github.com/Moosync/moosync-exts/releases/download/release-abc/app.moosync.koel-icon.png"
        base_entries = {
            "app.moosync.discord.rpc": discord,
            "app.moosync.koel": koel,
        }

        with patch.object(
            gen_manifest.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(
                args=["bazel"], returncode=0, stdout=xml_output, stderr=""
            ),
        ):
            changed = gen_manifest.detect_changed_targets("/workspace", base_entries)

        self.assertEqual(changed, ["//discord:discord"])

    def test_main_extracts_bundled_icon_asset_and_sets_url(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            msxt_path = os.path.join(tmpdir, "app.moosync.demo-universal.msxt")
            changed_dir = os.path.join(tmpdir, "dist")
            out_path = os.path.join(changed_dir, "manifest.pb")
            icon_bytes = b"\x89PNG\r\n\x1a\nfake"
            manifest = extensions_pb2.ExtensionManifest()
            manifest.package_name = "app.moosync.demo"
            manifest.display_name = "Demo"
            manifest.version = "1.0.0"
            manifest.icon = "icon.png"
            with zipfile.ZipFile(msxt_path, "w") as zf:
                zf.writestr("manifest.pb", manifest.SerializeToString())
                zf.writestr("icon.png", icon_bytes)

            with patch.object(
                sys,
                "argv",
                [
                    "gen_manifest",
                    "--out",
                    out_path,
                    "--release-url",
                    "https://github.com/Moosync/moosync-exts/releases/download/release-xyz",
                    "--changed-dir",
                    changed_dir,
                    msxt_path,
                ],
            ):
                gen_manifest.main()

            with open(out_path, "rb") as f:
                registry = extensions_pb2.ExtensionRegistryManifest.FromString(f.read())
            self.assertEqual(len(registry.extensions), 1)
            self.assertEqual(
                registry.extensions[0].icon,
                "https://github.com/Moosync/moosync-exts/releases/download/release-xyz/app.moosync.demo-icon.png",
            )
            icon_out = os.path.join(changed_dir, "app.moosync.demo-icon.png")
            self.assertTrue(os.path.isfile(icon_out))
            with open(icon_out, "rb") as f:
                self.assertEqual(f.read(), icon_bytes)

    def test_main_clears_missing_relative_icon_and_preserves_unchanged_icon_url(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            missing_msxt = os.path.join(tmpdir, "app.moosync.missing-universal.msxt")
            unchanged_msxt = os.path.join(tmpdir, "app.moosync.same-universal.msxt")
            base_path = os.path.join(tmpdir, "base.pb")
            changed_dir = os.path.join(tmpdir, "dist")
            out_path = os.path.join(changed_dir, "manifest.pb")

            missing_manifest = extensions_pb2.ExtensionManifest()
            missing_manifest.package_name = "app.moosync.missing"
            missing_manifest.display_name = "Missing"
            missing_manifest.version = "1.0.0"
            missing_manifest.icon = "assets/icon.png"
            with zipfile.ZipFile(missing_msxt, "w") as zf:
                zf.writestr("manifest.pb", missing_manifest.SerializeToString())

            same_manifest = extensions_pb2.ExtensionManifest()
            same_manifest.package_name = "app.moosync.same"
            same_manifest.display_name = "Same"
            same_manifest.version = "1.0.0"
            same_manifest.icon = "icon.png"
            with zipfile.ZipFile(unchanged_msxt, "w") as zf:
                zf.writestr("manifest.pb", same_manifest.SerializeToString())
                zf.writestr("icon.png", b"\x89PNG\r\n\x1a\nsame")

            base_registry = extensions_pb2.ExtensionRegistryManifest()
            base_registry.name = "Moosync Extensions"
            prev_same = base_registry.extensions.add()
            prev_same.package_name = "app.moosync.same"
            prev_same.display_name = "Same"
            prev_same.version = "1.0.0"
            prev_same.icon = "https://github.com/Moosync/moosync-exts/releases/download/release-old/app.moosync.same-icon.png"
            prev_build = prev_same.builds.add()
            prev_build.url = "https://github.com/Moosync/moosync-exts/releases/download/release-old/app.moosync.same-universal.msxt"
            with open(base_path, "wb") as f:
                f.write(base_registry.SerializeToString())

            with patch.object(
                sys,
                "argv",
                [
                    "gen_manifest",
                    "--out",
                    out_path,
                    "--base-manifest",
                    base_path,
                    "--release-url",
                    "https://github.com/Moosync/moosync-exts/releases/download/release-new",
                    "--changed-dir",
                    changed_dir,
                    missing_msxt,
                    unchanged_msxt,
                ],
            ):
                gen_manifest.main()

            with open(out_path, "rb") as f:
                registry = extensions_pb2.ExtensionRegistryManifest.FromString(f.read())
            by_pkg = {ext.package_name: ext for ext in registry.extensions}
            self.assertEqual(by_pkg["app.moosync.missing"].icon, "")
            self.assertEqual(
                by_pkg["app.moosync.same"].icon,
                "https://github.com/Moosync/moosync-exts/releases/download/release-old/app.moosync.same-icon.png",
            )
            self.assertFalse(os.path.exists(os.path.join(changed_dir, "app.moosync.same-icon.png")))


if __name__ == "__main__":
    unittest.main()
