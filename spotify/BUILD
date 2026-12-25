load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_python//python:defs.bzl", "py_binary", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

_SOLOIST_X86_64_BINS = {
    "soloist_v2.0.0_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_v2.0.0_2026-12-21",
        "sha256": "3a6746224091b07ac3071291175f480c953c4b13cac4a009b0b894dbaeda84e5",
        "sha512": "8e1503228b3ad0f5350f3c6d311d1324d28bbec45034ea352948925d1fbadbb68b7135f9b5ef07dc298be306e870af910216472273eea00d9b0679f6eaa08a05",
        "md5": "a2f1629c703e1c82a8c25be02c87b08e",
        "justification": "Spotify Soloist playback daemon (v2.0.0_2026-12-21)",
    },
    "soloist_v2.1.1_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-21",
        "sha256": "02913ebc411f939e709f2d74c934cfd2a913ea9c0d5d4a750eda29080f01269f",
        "sha512": "3987e5f6483cf6319c1e94119fb3b615eb9f21cb013cb7bcc1b9a6c6c0ad8fbc6af9a8fd24c699fc4a4f8f2412c4ad642ef4178d3ef509b08fa0eacf30239371",
        "md5": "1cc7580b95c67c87d4ffd11690900469",
        "justification": "Spotify Soloist playback daemon (v2.1.1_2026-12-21)",
    },
    "soloist_v2.1.1_2026-12-22": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-22",
        "sha256": "221e82ad403850a2c967f7197e82c0de0f4128f85293c47f5295e140d4229ada",
        "sha512": "5c1bbf13953ca1f210501966caaae94cd098264941ebccc73e31ba1fbdf3691a08d706e306fe9df95d7e6521c8dfc89f1f475b1b1d86c6f0304ba63462836732",
        "md5": "ca4a2b4d9f817b8d4859373eeba762a4",
        "justification": "Spotify Soloist playback daemon (v2.1.1_2026-12-22)",
    },
    "soloist_v2.1.1_2026-12-23": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-23",
        "sha256": "8829031b8d50d573a9b07a4a75bac732ffff6c81e86347c05887e855eef1c4ff",
        "sha512": "17a171a4e20b3f720480dbbca2e70715a73f3c9c4803627c3b7a32c071b723884fbc74a8a7efd66f246e26cffae1e86ab78b996aecdbfe9a880e75f40956662f",
        "md5": "0c5f55eaf7a49a1cd09ff943e07179a1",
        "justification": "Spotify Soloist playback daemon (v2.1.1_2026-12-23)",
    },
    "soloist_v2.1.1_2026-12-24": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-24",
        "sha256": "2937a9405dffa07fda818d28617646658893419e91704b9df6dd48f9e34b6903",
        "sha512": "04bb9040fbcc8793de31dc0453ea9b8aa8da34ba17bdbe9215486b1d6840bf5483cf8b101feea922360704d400d40d61f985fe222462452131d8ed640ff22712",
        "md5": "bd377101efcf3774ba9adca425d575e3",
        "justification": "Spotify Soloist playback daemon (v2.1.1_2026-12-24)",
    },
    "soloist_v2.1.1_2026-12-25": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-25",
        "sha256": "ea2b21588ae6627c5a03a18b4e3dfd20dc173af22b76f4e96ef855174a5c98ef",
        "sha512": "6df44eaa58746dc4d292b8cbffe4360483ddaf401bce78ce6f339715a58a382b02ecfe7fc1f9d554e6cde0233b640eab8464106425b81d06a6f3b97ec36c8b06",
        "md5": "5e812d0aecfcebd6b937425155dca88c",
        "justification": "Spotify Soloist playback daemon (v2.1.1_2026-12-25)",
    },
}

_SOLOIST_X86_64_ALIGNED_BINS = {
    "soloist_aligned_v2.0.0_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.0.0_2026-12-21",
        "sha256": "6eda26c037c44166413d89945bf18831c7f0fe24a9dc7db23aa455c4fe1b8e00",
        "sha512": "f266e7f11347eee745abf0effc0cf6a00242246db92f33900dea29232854cae671e703c785598f42aa97807ba9c688f8f24dd8d617f1dec1097cf8287814fafc",
        "md5": "65cb987ac4c89eac090cced0dc48cf6b",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.0.0_2026-12-21)",
    },
    "soloist_aligned_v2.1.1_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-21",
        "sha256": "26c85be264e7ef68b43be3d9f47c84f3bce19320661b6b6dc5fa9b278a8cb306",
        "sha512": "788d80a889154d6b118831df61504ef616f3b5a9d80f3d62e1ad97af6e5572c5936a58d556fd3f6dd4eeb10834ae6f6bb0a8603f6aab3774179e9fae4382fa8f",
        "md5": "812c797cebbd0023a855e920ece1b533",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_2026-12-21)",
    },
    "soloist_aligned_v2.1.1_2026-12-22": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-22",
        "sha256": "bfdb16b1043a74db26b9ba1463805e7d91b85a361dbc1c2c0f570c3a38de4e08",
        "sha512": "1d95c4b1dda449d2566c21d68c879c76938c24fbcc2bdbed0a206358c7775c28540cd965090e43fbdd00fd0eb75087fa93fff048aec0cd0410e4ac8b2772bcfe",
        "md5": "db69344dbd7c637e2bf06a875edd1dbb",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_2026-12-22)",
    },
    "soloist_aligned_v2.1.1_2026-12-23": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-23",
        "sha256": "87b7197d73c15fea690d319387ca1dcb597dbedc133bcc592935757023456c9d",
        "sha512": "e7488c1b9dac29da1b63cde2f4baca327b1024c2b0c71356c6e4521e2a7a6c3ee437a379baa47fbbd374d7c66345bf94144ec2780c38df87084c35a46957966b",
        "md5": "d9e02c32a3b69c739eac0bdc1f55512f",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_2026-12-23)",
    },
    "soloist_aligned_v2.1.1_2026-12-24": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-24",
        "sha256": "1b8edf63fac8e69cbb4ccbf3a1bc492ee5d6c11bda6c246470c01de4d57d576a",
        "sha512": "1e0b142a359770aaca4e1c6f775ec0e7f7b7236dc4a893f403a923eb770bd3eab1b19b512e0b2ab0618295bcba62fbd806139de4719a1d1d39798d82653e50ea",
        "md5": "94efa3a9f39b24618915ad854f84e375",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_2026-12-24)",
    },
    "soloist_aligned_v2.1.1_2026-12-25": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-25",
        "sha256": "e65a5b202576fa3ea2983a02832b3d4f34a892ef4db5e7d7730007ba77a4ca39",
        "sha512": "f55f53592e3d1f9cac8c9603cab3b719e743c219d11c9ee687a6abb57e76cf5f891c6c999832b212beffbe7fc47926b0b72dbea4a4d5d435b6815d0de6d4d60d",
        "md5": "4b6b54d0df5f33e9859b6423579a5632",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_2026-12-25)",
    },
}

_SOLOIST_ARM64_BINS = {
    "soloist_v2.0.0_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_v2.0.0_2026-12-21",
        "sha256": "1d08565439ea72d1bb7a689a42ef93ee096031258580c469b24f160a4972ba36",
        "sha512": "89b669450d7b3fbedb3db154173bc8a587674199169de0b8efc03b56444ec8ea6e84594cabb11cfd0057a86dfea32847eb7cc548a51eec93c0dda91a0fa0095c",
        "md5": "3eb78ed918e8fab134f628c35a0af4ec",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.0.0_2026-12-21)",
    },
    "soloist_v2.1.1_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-21",
        "sha256": "b27d85c727ed128c82f17130457900b837f6ad100ef7ac8d347b2aa88bbe29ce",
        "sha512": "7f6c65ce42ca4bd42b523d0d078fe7db594dbc8cb381d71a86ca08bfc88037851ee7f6d6da88d90376df7cb2446634facb8676cca9d593a2445e74febbcf38fc",
        "md5": "270f91e60873d0f1cf61c3e0b9a336b6",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-21)",
    },
    "soloist_v2.1.1_2026-12-22": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-22",
        "sha256": "58628d78819aaf9e77052d308819026eb654d1178239fe091b955e1636d3f141",
        "sha512": "9c80ad3a52452889292db72039d2fccf48d310ea4eb8bb5680eccd455eebf3becb89f765dabdd7b94a5cf241f41d4f4f8161c1d8ebade82743b7383d1f2891f8",
        "md5": "f4ef09a942d231693b8c80ace95ff5cb",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-22)",
    },
    "soloist_v2.1.1_2026-12-23": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-23",
        "sha256": "a678a36471012f6f6d4e94325cc5a2eec0e69c473a0d86ac55d9d171eed45d8c",
        "sha512": "c00eaa74764e83fb2b89e7d70ee41402b91c36fad1a4315b884d24267c5caa77a98d8caf231883ca711f9471012aa08648f3e54cc6658308a9104ed8b9a10f24",
        "md5": "5aa7508cc3f2be732beac1c50410134d",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-23)",
    },
    "soloist_v2.1.1_2026-12-24": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-24",
        "sha256": "d5c9562f2f51d8519ffa753725cfcd85ed6f9d2c9599e429a0d1b464c9010dfb",
        "sha512": "b7517347e7f3d17dec1eb49c6b92e2f472a0ca7cec7b3ac7641a97ad849cee145845217c8fce171c4ab94a1abc3d24a1aee9e4f05900e30efe768fd08201ea5a",
        "md5": "9374c688d57ea51a42a7b14b5840af06",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-24)",
    },
    "soloist_v2.1.1_2026-12-25": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2026-12-25",
        "sha256": "804baa7af2d6be576c0ea119d7c260a44eee4f37479ebad7a45cc0d3ae1f3f64",
        "sha512": "680f84eb2a0f6e63a9d92cf96b40c8c806318f9db888c6766de8135bd37742e20ee2c6abef1d3500b1a734468932e9ae965ce992f353f25fd1b172547d67cf95",
        "md5": "0cae7e5b9a42d0be162a4c237a3ed517",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-25)",
    },
}

_SOLOIST_ARM64_ALIGNED_BINS = {
    "soloist_aligned_v2.0.0_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.0.0_2026-12-21",
        "sha256": "1d08565439ea72d1bb7a689a42ef93ee096031258580c469b24f160a4972ba36",
        "sha512": "89b669450d7b3fbedb3db154173bc8a587674199169de0b8efc03b56444ec8ea6e84594cabb11cfd0057a86dfea32847eb7cc548a51eec93c0dda91a0fa0095c",
        "md5": "3eb78ed918e8fab134f628c35a0af4ec",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.0.0_2026-12-21)",
    },
    "soloist_aligned_v2.1.1_2026-12-21": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-21",
        "sha256": "b27d85c727ed128c82f17130457900b837f6ad100ef7ac8d347b2aa88bbe29ce",
        "sha512": "7f6c65ce42ca4bd42b523d0d078fe7db594dbc8cb381d71a86ca08bfc88037851ee7f6d6da88d90376df7cb2446634facb8676cca9d593a2445e74febbcf38fc",
        "md5": "270f91e60873d0f1cf61c3e0b9a336b6",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-21)",
    },
    "soloist_aligned_v2.1.1_2026-12-22": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-22",
        "sha256": "58628d78819aaf9e77052d308819026eb654d1178239fe091b955e1636d3f141",
        "sha512": "9c80ad3a52452889292db72039d2fccf48d310ea4eb8bb5680eccd455eebf3becb89f765dabdd7b94a5cf241f41d4f4f8161c1d8ebade82743b7383d1f2891f8",
        "md5": "f4ef09a942d231693b8c80ace95ff5cb",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-22)",
    },
    "soloist_aligned_v2.1.1_2026-12-23": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-23",
        "sha256": "a678a36471012f6f6d4e94325cc5a2eec0e69c473a0d86ac55d9d171eed45d8c",
        "sha512": "c00eaa74764e83fb2b89e7d70ee41402b91c36fad1a4315b884d24267c5caa77a98d8caf231883ca711f9471012aa08648f3e54cc6658308a9104ed8b9a10f24",
        "md5": "5aa7508cc3f2be732beac1c50410134d",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-23)",
    },
    "soloist_aligned_v2.1.1_2026-12-24": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-24",
        "sha256": "d5c9562f2f51d8519ffa753725cfcd85ed6f9d2c9599e429a0d1b464c9010dfb",
        "sha512": "b7517347e7f3d17dec1eb49c6b92e2f472a0ca7cec7b3ac7641a97ad849cee145845217c8fce171c4ab94a1abc3d24a1aee9e4f05900e30efe768fd08201ea5a",
        "md5": "9374c688d57ea51a42a7b14b5840af06",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-24)",
    },
    "soloist_aligned_v2.1.1_2026-12-25": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2026-12-25",
        "sha256": "804baa7af2d6be576c0ea119d7c260a44eee4f37479ebad7a45cc0d3ae1f3f64",
        "sha512": "680f84eb2a0f6e63a9d92cf96b40c8c806318f9db888c6766de8135bd37742e20ee2c6abef1d3500b1a734468932e9ae965ce992f353f25fd1b172547d67cf95",
        "md5": "0cae7e5b9a42d0be162a4c237a3ed517",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_2026-12-25)",
    },
}

_AAUDIO_SINK_BIN = {
    "path": "{DATA_DIR}/bin/aaudio_sink",
    "bundle_file": "aaudio_sink",
    "justification": "AAudio shared-memory audio sink for Spotify Soloist on Android x86_64",
}

_AAUDIO_SINK_ARM64_BIN = {
    "path": "{DATA_DIR}/bin/aaudio_sink",
    "bundle_file": "aaudio_sink",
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
            "binaries": _SOLOIST_X86_64_BINS,
        },
        "macos/x86_64": {
            "binaries": _SOLOIST_X86_64_BINS,
        },
        "windows/x86_64": {
            "binaries": _SOLOIST_X86_64_BINS,
        },
        "android/x86_64": {
            "bundle_files": [
                "//spotify/glibc:glibc_x86_64_tar_gz",
                "//spotify/aaudio_sink:aaudio_sink",
            ],
            "binaries": _SOLOIST_X86_64_BINS | _SOLOIST_X86_64_ALIGNED_BINS | {
                "aaudio_sink": _AAUDIO_SINK_BIN,
            },
        },
        "android/aarch64": {
            "bundle_files": [
                "//spotify/glibc:glibc_arm64_tar_gz",
                "//spotify/aaudio_sink:aaudio_sink",
            ],
            "binaries": _SOLOIST_ARM64_BINS | _SOLOIST_ARM64_ALIGNED_BINS | {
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
    version = "0.1.12",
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
