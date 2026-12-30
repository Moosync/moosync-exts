load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

rust_extension(
    name = "koel",
    package_name = "app.moosync.koel",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = [
        "*",
    ],
    scopes = [
        PROVIDER_SCOPES.PLAYLISTS,
        PROVIDER_SCOPES.PLAYLIST_SONGS,
        PROVIDER_SCOPES.PLAYBACK_DETAILS,
        PROVIDER_SCOPES.SEARCH,
        PROVIDER_SCOPES.ACCOUNTS,
        PROVIDER_SCOPES.ALBUM_SONGS,
        PROVIDER_SCOPES.ARTIST_SONGS,
        PROVIDER_SCOPES.SCROBBLE,
        PROVIDER_SCOPES.RECOMMENDATIONS,
        PROVIDER_SCOPES.ANALYTICS,
    ],
    display_name = "Koel",
    edition = "2024",
    icon = "assets/icon.png",
    version = "0.0.2",
    deps = [
        "@koel_crates//:serde",
        "@koel_crates//:serde_json",
        "@koel_crates//:urlencoding",
    ],
)

moounit_test(
    name = "test",
    srcs = ["test.py"],
    debug = True,
    extension = ":koel",
)

rust_library(
    name = "url_parser",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [":url_parser"],
)

rust_test(
    name = "pagination_test",
    srcs = ["src/pagination.rs"],
    edition = "2024",
    deps = [
        "@koel_crates//:serde",
        "@koel_crates//:serde_json",
    ],
)

rust_test(
    name = "cache_keys_test",
    srcs = ["src/cache_keys.rs"],
    edition = "2024",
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
