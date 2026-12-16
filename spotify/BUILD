load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_python//python:defs.bzl", "py_binary")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

_SOLOIST_BIN = {
    "path": "{DATA_DIR}/bin/soloist",
    "sha256": "4ba20e3036e649e9367407c6c70c9a6bc64fb59bc191e43b7257d567a60fb5c5",
    "sha512": "19f74db093fbcce28fcad6e776ed92d67bca3abcaadac814dcaac23ce9e0aa71d6de27bc86a22a0825abe6881359c0b8162cd9d1ab9047231f7f0f3669790fb8",
    "md5": "29d5146976da80fb730b17296fe206f9",
    "justification": "Spotify Soloist playback daemon for Spotify Premium streaming",
}

_SOLOIST_ANDROID_X86_64_BIN = {
    "path": "{DATA_DIR}/bin/soloist_android_x86_64",
    "sha256": "17a286e9399a637f4d9b3beb56898e83d1a25a440df11ab34798c0b6ea031e29",
    "sha512": "4f55b7ac7a90558d54e9622f120466d6f7c54bfc2c9a6c641ee536c5a22f5821c4c1606db1aa1d4ec01de0207c15141e191a1be0bf09629ef113493b095c3403",
    "md5": "31e635d2e24a51ff16f618713912bf75",
    "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64",
}

_SOLOIST_ARM64_BIN = {
    "path": "{DATA_DIR}/bin/soloist",
    "sha256": "d50be258e7db69f6bb1d968295db68dcd3f5e1f951ca08bf1fd7cbf12f1b5ed1",
    "sha512": "45663887ffe5d124b05105e371b2eb1eca8489a1a58059101b85b8d03410621a1310cc0bce12421ca55caaf15a7bc832fdbc33ea0a8f093f8b4d2f03e16a3855",
    "md5": "d4958de332d941e49d7d41386da60b7f",
    "justification": "Spotify Soloist playback daemon for Android arm64",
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
                "soloist_android_x86_64": _SOLOIST_ANDROID_X86_64_BIN,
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
    version = "0.1.0",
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

py_binary(
    name = "update_hashes",
    srcs = ["tools/update_hashes.py"],
    deps = ["@extensions_sdk//tools:elf_align_lib"],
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
    deps = ["@extensions_sdk//tools:elf_align_lib"],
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
