load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("@soundcloud_crates//:defs.bzl", "all_crate_deps")

package(default_visibility = ["//visibility:public"])

rust_extension(
    name = "soundcloud",
    package_name = "app.moosync.soundcloud",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = [
        "soundcloud.com",
        "*.soundcloud.com",
        "*.sndcdn.com",
        "*.soundcloud.cloud",
    ],
    display_name = "Soundcloud",
    edition = "2024",
    icon = "assets/icon.png",
    scopes = [
        PROVIDER_SCOPES.SEARCH,
        PROVIDER_SCOPES.PLAYBACK_DETAILS,
        PROVIDER_SCOPES.PLAYLISTS,
        PROVIDER_SCOPES.PLAYLIST_SONGS,
        PROVIDER_SCOPES.ARTIST_SONGS,
        PROVIDER_SCOPES.ALBUM_SONGS,
        PROVIDER_SCOPES.RECOMMENDATIONS,
        PROVIDER_SCOPES.ACCOUNTS,
        PROVIDER_SCOPES.ANALYTICS,
    ],
    version = "2.3.1",
    webview_keys = [
        {
            "storage": "cookie",
            "origin": "https://soundcloud.com",
            "key": "oauth_token",
            "justification": "Authenticate with SoundCloud to access your library playlists and stream Go+ tracks",
        },
        {
            "storage": "cookie",
            "origin": "https://soundcloud.com",
            "key": "oauth_refresh_token",
            "justification": "Refresh expired SoundCloud sessions without requiring repeated sign-ins",
        },
    ],
    deps = all_crate_deps(),
)

rust_library(
    name = "soundcloud_models",
    srcs = ["src/models.rs"],
    edition = "2024",
    deps = all_crate_deps(),
)

rust_test(
    name = "models_test",
    srcs = ["tests/models_test.rs"],
    edition = "2024",
    deps = [":soundcloud_models"] + all_crate_deps(),
)

rust_library(
    name = "soundcloud_auth",
    srcs = ["src/auth.rs"],
    edition = "2024",
    deps = all_crate_deps(),
)

rust_test(
    name = "auth_test",
    srcs = ["tests/auth_test.rs"],
    edition = "2024",
    deps = [":soundcloud_auth"] + all_crate_deps(),
)

rust_library(
    name = "soundcloud_drm",
    srcs = ["src/drm.rs"],
    edition = "2024",
    deps = all_crate_deps(),
)

rust_test(
    name = "drm_test",
    srcs = ["tests/drm_test.rs"],
    edition = "2024",
    deps = [":soundcloud_drm"] + all_crate_deps(),
)

rust_library(
    name = "url_parser",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
    deps = [
        "@soundcloud_crates//:url",
    ],
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [":url_parser"],
)

rust_library(
    name = "soundcloud_matching",
    srcs = ["src/matching.rs"],
    edition = "2024",
)

rust_test(
    name = "matching_test",
    srcs = ["tests/matching_test.rs"],
    edition = "2024",
    deps = [":soundcloud_matching"],
)

rust_library(
    name = "recommendations_helper_lib",
    srcs = ["src/recommendations/helper.rs"],
    edition = "2024",
)

rust_test(
    name = "recommendations_helper_test",
    srcs = ["src/recommendations/helper.rs"],
    edition = "2024",
)

test_suite(
    name = "unit_tests",
    tests = [
        ":auth_test",
        ":drm_test",
        ":matching_test",
        ":models_test",
        ":recommendations_helper_test",
        ":url_parser_test",
    ],
)
moounit_test(
    name = "test",
    srcs = ["test.py"],
    data = glob(
        [".env"],
        allow_empty = True,
    ),
    debug = True,
    extension = ":soundcloud",
)
