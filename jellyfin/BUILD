load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@jellyfin_crates//:defs.bzl", "all_crate_deps")
load("@rules_python//python:defs.bzl", "py_binary")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("//jellyfin:openapi_files.bzl", "OPENAPI_GENERATED_SRCS")

package(default_visibility = ["//visibility:public"])

py_binary(
    name = "gen_openapi_tool",
    srcs = ["tools/gen_openapi.py"],
    legacy_create_init = 0,
    main = "tools/gen_openapi.py",
)

genrule(
    name = "generate_openapi",
    srcs = ["openapi/jellyfin-openapi-stable.json"],
    outs = OPENAPI_GENERATED_SRCS,
    cmd = "$(location :gen_openapi_tool) --java $(JAVABASE)/bin/java --jar $(location @openapi_generator_cli//file) --input $(location openapi/jellyfin-openapi-stable.json) --output $(RULEDIR)/gen",
    toolchains = ["@bazel_tools//tools/jdk:current_host_java_runtime"],
    tools = [
        ":gen_openapi_tool",
        "@openapi_generator_cli//file",
    ],
)

rust_library(
    name = "jellyfin_openapi",
    srcs = [":generate_openapi"],
    crate_name = "jellyfin_openapi",
    crate_root = "gen/src/lib.rs",
    edition = "2021",
    proc_macro_deps = all_crate_deps(proc_macro = True),
    rustc_flags = ["-Awarnings"],
    deps = [
        "@jellyfin_crates//:percent-encoding",
        "@jellyfin_crates//:reqwest",
        "@jellyfin_crates//:reqwest-middleware",
        "@jellyfin_crates//:serde",
        "@jellyfin_crates//:serde_json",
        "@jellyfin_crates//:serde_with",
        "@jellyfin_crates//:url",
    ],
)

rust_extension(
    name = "jellyfin",
    package_name = "app.moosync.jellyfin",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = {
        "*": "Connect to user-configured self-hosted Jellyfin or Emby server",
    },
    display_name = "Jellyfin / Emby",
    edition = "2024",
    icon = "assets/icon.png",
    proc_macro_deps = all_crate_deps(proc_macro = True),
    scopes = {
        PROVIDER_SCOPES.ACCOUNTS: "Authenticate with Jellyfin or Emby using password, Quick Connect, or API key",
        PROVIDER_SCOPES.SEARCH: "Search songs, albums, artists, and playlists on your Jellyfin or Emby server",
        PROVIDER_SCOPES.PLAYLISTS: "Fetch user playlists and virtual library playlists",
        PROVIDER_SCOPES.PLAYLIST_SONGS: "Fetch tracks inside playlists and virtual collections",
        PROVIDER_SCOPES.ALBUM_SONGS: "Fetch tracks belonging to albums",
        PROVIDER_SCOPES.ARTIST_SONGS: "Fetch tracks belonging to artists",
        PROVIDER_SCOPES.PLAYBACK_DETAILS: "Resolve direct or transcoded audio stream URLs",
        PROVIDER_SCOPES.RECOMMENDATIONS: "Generate Instant Mix and discovery recommendations",
        PROVIDER_SCOPES.ANALYTICS: "Seed Explore recommendations from Moosync listening history and top artists",
        PROVIDER_SCOPES.COVER_ART: "Fetch album, song, and artist artwork from Jellyfin or Emby",
        PROVIDER_SCOPES.LYRICS: "Fetch synced and plain lyrics from Jellyfin or Emby",
        PROVIDER_SCOPES.SCROBBLE: "Mark tracks as played when playback reaches scrobble threshold",
        PROVIDER_SCOPES.PLAYER_DATA_EVENTS: "Report now-playing track changes to Jellyfin or Emby",
        PROVIDER_SCOPES.PLAYER_UI_EVENTS: "Report pause, resume, end, and seek progress to Jellyfin or Emby",
        PROVIDER_SCOPES.SONG_CONTEXT_MENU: "Toggle favorite status for Jellyfin or Emby tracks",
        PROVIDER_SCOPES.PLAYLIST_CONTEXT_MENU: "Refresh cached playlists from the server",
    },
    version = "0.1.0",
    deps = [":jellyfin_openapi"] + all_crate_deps(normal = True),
)

moounit_test(
    name = "test",
    srcs = ["test.py"],
    debug = True,
    extension = ":jellyfin",
)

rust_library(
    name = "url_parser",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
    deps = [
        "@jellyfin_crates//:url",
    ],
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [":url_parser"],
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
