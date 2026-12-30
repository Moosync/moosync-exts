load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

rust_extension(
    name = "lastfm",
    package_name = "app.moosync.lastfm",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = [
        "ws.audioscrobbler.com",
    ],
    scopes = [
        PROVIDER_SCOPES.SCROBBLE,
        PROVIDER_SCOPES.ACCOUNTS,
        PROVIDER_SCOPES.PLAYER_DATA_EVENTS,
        PROVIDER_SCOPES.RECOMMENDATIONS,
        PROVIDER_SCOPES.ANALYTICS,
    ],
    display_name = "LastFM",
    edition = "2024",
    icon = "assets/icon.png",
    version = "0.0.3",
    deps = [
        "@lastfm_crates//:md-5",
        "@lastfm_crates//:url",
    ],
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

moounit_test(
    name = "test",
    srcs = ["test.py"],
    debug = True,
    extension = ":lastfm",
)
