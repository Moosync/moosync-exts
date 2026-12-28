load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("@subsonic_crates//:defs.bzl", "all_crate_deps")

package(default_visibility = ["//visibility:public"])

rust_extension(
    name = "subsonic",
    package_name = "app.moosync.subsonic",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = {
        "*": "Connect to the user-configured self-hosted Subsonic or OpenSubsonic server",
    },
    display_name = "Subsonic",
    edition = "2024",
    icon = "assets/icon.png",
    scopes = {
        PROVIDER_SCOPES.ACCOUNTS: "Authenticate with the user's Subsonic or OpenSubsonic server and track connection status",
        PROVIDER_SCOPES.SEARCH: "Search songs, albums, artists, and playlists on the Subsonic server",
        PROVIDER_SCOPES.PLAYLISTS: "List user playlists and virtual smart playlists from the Subsonic server",
        PROVIDER_SCOPES.PLAYLIST_SONGS: "Fetch tracks in Subsonic playlists and virtual smart playlists",
        PROVIDER_SCOPES.ARTIST_SONGS: "Fetch songs and discographies for artists from the Subsonic server",
        PROVIDER_SCOPES.ALBUM_SONGS: "Fetch tracks for albums from the Subsonic server",
        PROVIDER_SCOPES.RECOMMENDATIONS: "Generate personalized song recommendations using Subsonic similar songs and random mixes",
        PROVIDER_SCOPES.PLAYBACK_DETAILS: "Resolve authenticated audio streaming URLs and transcoding options for playback",
        PROVIDER_SCOPES.COVER_ART: "Fetch cover artwork URLs for songs, albums, and artists from the Subsonic server",
        PROVIDER_SCOPES.LYRICS: "Fetch synced OpenSubsonic lyrics or classic Subsonic lyrics for tracks",
        PROVIDER_SCOPES.SCROBBLE: "Submit playback scrobbles to the Subsonic server",
        PROVIDER_SCOPES.PLAYER_DATA_EVENTS: "Report currently playing Subsonic tracks as Now Playing on the server",
        PROVIDER_SCOPES.SONG_CONTEXT_MENU: "Add Star and Unstar actions for Subsonic tracks in song context menus",
        PROVIDER_SCOPES.PLAYLIST_CONTEXT_MENU: "Add Refresh action for Subsonic playlists in playlist context menus",
        PROVIDER_SCOPES.ANALYTICS: "Read local Moosync listening history and top artists/genres to seed Subsonic recommendations",
    },
    version = "0.0.1",
    deps = all_crate_deps(),
)

rust_library(
    name = "matching_lib",
    srcs = ["src/matching.rs"],
    edition = "2024",
    deps = [
        "@subsonic_crates//:fnv",
    ],
)

rust_test(
    name = "matching_test",
    srcs = ["src/matching.rs"],
    edition = "2024",
    deps = [
        "@subsonic_crates//:fnv",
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

rust_library(
    name = "url_parser",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
    deps = [
        "@subsonic_crates//:url",
    ],
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [":url_parser"],
)

test_suite(
    name = "unit_tests",
    tests = [
        ":matching_test",
        ":recommendations_helper_test",
        ":url_parser_test",
    ],
)

moounit_test(
    name = "test",
    srcs = ["test.py"],
    debug = True,
    extension = ":subsonic",
)
