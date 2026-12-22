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
        PROVIDER_SCOPES.PLAYLIST_SONGS,
        PROVIDER_SCOPES.ARTIST_SONGS,
        PROVIDER_SCOPES.ALBUM_SONGS,
    ],
    version = "2.2.0",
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

moounit_test(
    name = "test",
    srcs = ["test.py"],
    debug = True,
    extension = ":soundcloud",
)
