load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_python//python:defs.bzl", "py_binary", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

_SOLOIST_BIN = {
    "path": "{DATA_DIR}/bin/soloist",
    "sha256": "3a6746224091b07ac3071291175f480c953c4b13cac4a009b0b894dbaeda84e5",
    "sha512": "8e1503228b3ad0f5350f3c6d311d1324d28bbec45034ea352948925d1fbadbb68b7135f9b5ef07dc298be306e870af910216472273eea00d9b0679f6eaa08a05",
    "md5": "a2f1629c703e1c82a8c25be02c87b08e",
    "justification": "Spotify Soloist playback daemon for Spotify Premium streaming",
}

_SOLOIST_X86_64_ALIGNED_BIN = {
    "path": "{DATA_DIR}/bin/soloist_aligned",
    "sha256": "6eda26c037c44166413d89945bf18831c7f0fe24a9dc7db23aa455c4fe1b8e00",
    "sha512": "f266e7f11347eee745abf0effc0cf6a00242246db92f33900dea29232854cae671e703c785598f42aa97807ba9c688f8f24dd8d617f1dec1097cf8287814fafc",
    "md5": "65cb987ac4c89eac090cced0dc48cf6b",
    "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64",
}

_SOLOIST_ARM64_BIN = {
    "path": "{DATA_DIR}/bin/soloist",
    "sha256": "1d08565439ea72d1bb7a689a42ef93ee096031258580c469b24f160a4972ba36",
    "sha512": "89b669450d7b3fbedb3db154173bc8a587674199169de0b8efc03b56444ec8ea6e84594cabb11cfd0057a86dfea32847eb7cc548a51eec93c0dda91a0fa0095c",
    "md5": "3eb78ed918e8fab134f628c35a0af4ec",
    "justification": "Spotify Soloist playback daemon for Android arm64",
}

_SOLOIST_ARM64_ALIGNED_BIN = {
    "path": "{DATA_DIR}/bin/soloist_aligned",
    "sha256": "1d08565439ea72d1bb7a689a42ef93ee096031258580c469b24f160a4972ba36",
    "sha512": "89b669450d7b3fbedb3db154173bc8a587674199169de0b8efc03b56444ec8ea6e84594cabb11cfd0057a86dfea32847eb7cc548a51eec93c0dda91a0fa0095c",
    "md5": "3eb78ed918e8fab134f628c35a0af4ec",
    "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64",
}

_AAUDIO_SINK_BIN = {
    "path": "{DATA_DIR}/bin/aaudio_sink",
    "sha256": "78257a16e2454ff955327c28378dc725be4d3822363b3af022bb0534c00a1c8f",
    "sha512": "3b617f6982978072bea4f30b97a6dc6d7347b28dda29657c1a24c96ada3ee38653291f87f1300626f358e1147e2988c75e9670e45887267c14dea8286109e2a7",
    "md5": "8ad94c62707d55320211736335818d99",
    "justification": "AAudio shared-memory audio sink for Spotify Soloist on Android x86_64",
}

_AAUDIO_SINK_ARM64_BIN = {
    "path": "{DATA_DIR}/bin/aaudio_sink",
    "sha256": "b8bfd9231e3e42d36cbc9e26787e495c2c2f9b601f65f20c32de9a23d50a9337",
    "sha512": "7c49509724b363662e8a3298ac7cdeb074f08275177456fe7bd94beafc12c5b602e15c776f1e254816306685ba2c39805ae0193792ed235c4e1687a540880fa4",
    "md5": "bc6b5d70dcebbd99738d984e28606f7b",
    "justification": "AAudio shared-memory audio sink for Spotify Soloist on Android arm64",
}

rust_extension(
    name = "spotify",
    package_name = "app.moosync.spotify",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = [
        "*",
    ],
    allowed_paths = {
        "{EXT_DIR}": "/ext",
        "{DATA_DIR}/bin": "/cache/bin",
        "{DATA_DIR}/glibc": "/cache/glibc",
        "{DATA_DIR}/soloist_data": "/cache/soloist_data",
    },
    platforms = {
        "linux/x86_64": {
            "binaries": {
                "soloist": _SOLOIST_BIN,
            },
        },
        "macos/x86_64": {
            "binaries": {
                "soloist": _SOLOIST_BIN,
            },
        },
        "windows/x86_64": {
            "binaries": {
                "soloist": _SOLOIST_BIN,
            },
        },
        "android/x86_64": {
            "bundle_files": [
                "//spotify/glibc:glibc_x86_64_tar_gz",
                "//spotify/aaudio_sink:aaudio_sink",
            ],
            "binaries": {
                "soloist": _SOLOIST_BIN,
                "soloist_aligned": _SOLOIST_X86_64_ALIGNED_BIN,
                "aaudio_sink": _AAUDIO_SINK_BIN,
            },
        },
        "android/aarch64": {
            "bundle_files": [
                "//spotify/glibc:glibc_arm64_tar_gz",
                "//spotify/aaudio_sink:aaudio_sink",
            ],
            "binaries": {
                "soloist": _SOLOIST_ARM64_BIN,
                "soloist_aligned": _SOLOIST_ARM64_ALIGNED_BIN,
                "aaudio_sink": _AAUDIO_SINK_ARM64_BIN,
            },
        },
    },
    scopes = [
        PROVIDER_SCOPES.ACCOUNTS,
        PROVIDER_SCOPES.SEARCH,
        PROVIDER_SCOPES.PLAYLIST_SONGS,
        PROVIDER_SCOPES.PLAYLISTS,
        PROVIDER_SCOPES.ARTIST_SONGS,
        PROVIDER_SCOPES.ALBUM_SONGS,
        PROVIDER_SCOPES.RECOMMENDATIONS,
        PROVIDER_SCOPES.PLAYER_PROVIDER,
        PROVIDER_SCOPES.PLAYER_DATA_EVENTS,
        PROVIDER_SCOPES.PLAYER_UI_EVENTS,
        PROVIDER_SCOPES.ANALYTICS,
    ],
    display_name = "Spotify",
    edition = "2024",
    icon = "assets/icon.png",
    version = "0.1.4",
    deps = [
        "@spotify_crates//:chrono",
        "@spotify_crates//:flate2",
        "@spotify_crates//:futures",
        "@spotify_crates//:hmac",
        "@spotify_crates//:oauth2",
        "@spotify_crates//:object",
        "@spotify_crates//:regex",
        "@spotify_crates//:reqwest",
        "@spotify_crates//:rspotify",
        "@spotify_crates//:serde",
        "@spotify_crates//:serde_json",
        "@spotify_crates//:sha1",
        "@spotify_crates//:tar",
        "@spotify_crates//:url",
        "@spotify_crates//:zip",
    ],
)

moounit_test(
    name = "test",
    srcs = ["test.py"],
    data = glob([".env"], allow_empty = True),
    debug = True,
    extension = ":spotify",
)

rust_library(
    name = "elf_align_lib",
    srcs = ["src/soloist/elf_align.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:object",
    ],
)

rust_binary(
    name = "elf_align_cli",
    srcs = ["tools/elf_align_cli.rs"],
    edition = "2024",
    deps = [
        ":elf_align_lib",
    ],
)

rust_library(
    name = "soloist_binary_paths",
    srcs = ["src/soloist/binary_paths.rs"],
    edition = "2024",
)

rust_test(
    name = "soloist_binary_paths_test",
    srcs = ["tests/soloist_binary_paths_test.rs"],
    edition = "2024",
    deps = [
        ":elf_align_lib",
        ":soloist_binary_paths",
    ],
)

py_binary(
    name = "update_hashes",
    srcs = ["tools/update_hashes.py"],
    data = [":elf_align_cli"],
    env = {"ELF_ALIGN_BIN": "$(rootpath :elf_align_cli)"},
)

py_test(
    name = "update_hashes_test",
    srcs = [
        "tools/update_hashes.py",
        "tools/update_hashes_test.py",
    ],
    data = [":elf_align_cli"],
    env = {"ELF_ALIGN_BIN": "$(rootpath :elf_align_cli)"},
    main = "tools/update_hashes_test.py",
)

py_binary(
    name = "update_aaudio_hashes",
    srcs = ["tools/update_hashes.py"],
    main = "tools/update_hashes.py",
    args = [
        "--binary",
        "aaudio_sink",
        "aaudio_sink_arm64",
        "--aaudio-sink=$(location //spotify/aaudio_sink:aaudio_sink_x86_64)",
        "--aaudio-sink-arm64=$(location //spotify/aaudio_sink:aaudio_sink_arm64)",
    ],
    data = [
        "//spotify/aaudio_sink:aaudio_sink_x86_64",
        "//spotify/aaudio_sink:aaudio_sink_arm64",
    ],
)

rust_test(
    name = "elf_align_test",
    srcs = ["src/soloist/elf_align.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:object",
    ],
)

rust_library(
    name = "soloist_parser",
    srcs = ["src/soloist/parser.rs"],
    edition = "2024",
)

rust_test(
    name = "soloist_parser_test",
    srcs = ["tests/soloist_parser_test.rs"],
    edition = "2024",
    deps = [":soloist_parser"],
)

rust_test(
    name = "soloist_state_test",
    srcs = [
        "src/soloist/client.rs",
        "src/soloist/state.rs",
        "tests/soloist_state_test.rs",
    ],
    crate_root = "tests/soloist_state_test.rs",
    edition = "2024",
    deps = [
        "@spotify_crates//:serde",
        "@spotify_crates//:serde_json",
    ],
)

rust_library(
    name = "recommendations_helper",
    srcs = ["src/recommendations_helper.rs"],
    edition = "2024",
)

rust_test(
    name = "recommendations_helper_test",
    srcs = ["tests/recommendations_helper_test.rs"],
    edition = "2024",
    deps = [":recommendations_helper"],
)

rust_library(
    name = "spotapi_helpers",
    srcs = ["src/spotapi_helpers.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:hmac",
        "@spotify_crates//:regex",
        "@spotify_crates//:sha1",
    ],
)

rust_test(
    name = "spotapi_test",
    srcs = ["tests/spotapi_test.rs"],
    edition = "2024",
    deps = [":spotapi_helpers"],
)

rust_library(
    name = "guidance_helper",
    srcs = ["src/guidance.rs"],
    edition = "2024",
)

rust_test(
    name = "guidance_test",
    srcs = ["tests/guidance_test.rs"],
    edition = "2024",
    deps = [":guidance_helper"],
)
