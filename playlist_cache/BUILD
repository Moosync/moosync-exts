load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

rust_library(
    name = "playlist_cache_core",
    srcs = [
        "src/lib.rs",
        "src/lib_test.rs",
    ],
    crate_root = "src/lib.rs",
    edition = "2024",
)

rust_extension(
    name = "playlist_cache",
    package_name = "app.moosync.playlist_cache",
    srcs = ["src/main.rs"],
    display_name = "Playlist Cache",
    scopes = {
        PROVIDER_SCOPES.PLAYLIST_CONTEXT_MENU: "Show a Download Playlist action in the playlist context menu",
        PROVIDER_SCOPES.PROVIDER_ACCESS: "Fetch tracks from remote playlists via their source extension",
        PROVIDER_SCOPES.PLAYER_CONTROLS: "Schedule playlist songs for background preload and audio caching",
    },
    version = "2.0.0",
    deps = [":playlist_cache_core"],
)

rust_test(
    name = "playlist_cache_core_test",
    crate = ":playlist_cache_core",
)
