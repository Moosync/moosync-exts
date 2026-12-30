load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("@apple_music_crates//:defs.bzl", "all_crate_deps")

package(default_visibility = ["//visibility:public"])

alias(
    name = "protoc",
    actual = "@protobuf//:protoc",
)

rust_extension(
    name = "apple_music",
    srcs = glob(["src/**/*.rs"]),
    package_name = "app.moosync.apple.music",
    display_name = "Apple Music",
    icon = "assets/icon.png",
    allowed_hosts = [
        "*",
    ],
    webview_keys = [
        {
            "storage": "cookie",
            "origin": "https://music.apple.com",
            "key": "media-user-token",
            "justification": "Authenticate with Apple Music to access your library playlists and stream full tracks",
        },
    ],
    scopes = [
        PROVIDER_SCOPES.SEARCH,
        PROVIDER_SCOPES.PLAYLISTS,
        PROVIDER_SCOPES.PLAYLIST_SONGS,
        PROVIDER_SCOPES.ALBUM_SONGS,
        PROVIDER_SCOPES.ARTIST_SONGS,
        PROVIDER_SCOPES.RECOMMENDATIONS,
        PROVIDER_SCOPES.PLAYBACK_DETAILS,
        PROVIDER_SCOPES.ACCOUNTS,
        PROVIDER_SCOPES.ANALYTICS,
    ],
    deps = all_crate_deps(),
    version = "0.0.1",
)

moounit_test(
    name = "test",
    srcs = ["test.py"],
    data = glob(
        [".env"],
        allow_empty = True,
    ),
    debug = True,
    extension = ":apple_music",
)

rust_library(
    name = "pagination_lib",
    srcs = ["src/pagination.rs"],
    edition = "2024",
    deps = [
        "@apple_music_crates//:url",
    ],
)

rust_test(
    name = "pagination_test",
    srcs = ["tests/pagination_test.rs"],
    edition = "2024",
    deps = [
        ":pagination_lib",
    ],
)

rust_library(
    name = "matching_lib",
    srcs = ["src/matching.rs"],
    edition = "2024",
    deps = [
        "@apple_music_crates//:url",
    ],
)

rust_test(
    name = "matching_test",
    srcs = ["tests/matching_test.rs"],
    edition = "2024",
    deps = [
        ":matching_lib",
    ],
)

rust_library(
    name = "url_parser",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
    deps = [
        "@apple_music_crates//:url",
    ],
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [
        ":url_parser",
    ],
)

rust_library(
    name = "pssh_lib",
    srcs = ["src/pssh.rs"],
    edition = "2024",
    deps = [
        "@apple_music_crates//:base64",
    ],
)

rust_test(
    name = "pssh_test",
    srcs = ["tests/pssh_test.rs"],
    edition = "2024",
    deps = [
        ":pssh_lib",
        "@apple_music_crates//:base64",
    ],
)

rust_library(
    name = "recommendations_helper_lib",
    srcs = ["src/recommendations/helper.rs"],
    edition = "2024",
    deps = [
        "@apple_music_crates//:serde_json",
    ],
)

rust_test(
    name = "recommendations_helper_test",
    srcs = ["src/recommendations/helper.rs"],
    edition = "2024",
    deps = [
        "@apple_music_crates//:serde_json",
    ],
)

test_suite(
    name = "unit_tests",
    tests = [
        ":matching_test",
        ":pagination_test",
        ":pssh_test",
        ":recommendations_helper_test",
        ":url_parser_test",
    ],
)
