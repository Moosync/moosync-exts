load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("@tidal_crates//:defs.bzl", "all_crate_deps")

package(default_visibility = ["//visibility:public"])

rust_extension(
    name = "tidal",
    package_name = "app.moosync.tidal",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = {
        "auth.tidal.com": "Authenticate with TIDAL OAuth 2.0 Device Code flow and refresh access tokens",
        "login.tidal.com": "Resolve TIDAL login verification URLs",
        "api.tidal.com": "Search catalog, fetch tracks/albums/artists/playlists, lyrics, recommendations, and stream manifests",
        "listen.tidal.com": "Resolve TIDAL web URLs and fallback endpoints",
        "resources.tidal.com": "Fetch high-resolution TIDAL cover art and artist imagery",
        "raw.githubusercontent.com": "Fetch up-to-date TIDAL v1 OAuth Device Code client credentials",
    },
    display_name = "TIDAL",
    edition = "2024",
    icon = "assets/icon.png",
    scopes = {
        PROVIDER_SCOPES.ACCOUNTS: "Authenticate with TIDAL via v1 OAuth 2.0 Device Code flow",
        PROVIDER_SCOPES.SEARCH: "Search tracks, albums, artists, and playlists and resolve TIDAL URLs",
        PROVIDER_SCOPES.PLAYLISTS: "List user playlists, favorite playlists, and virtual Favorite Tracks playlist",
        PROVIDER_SCOPES.PLAYLIST_SONGS: "Fetch tracks inside TIDAL playlists and Favorite Tracks",
        PROVIDER_SCOPES.ALBUM_SONGS: "Fetch tracks belonging to a TIDAL album",
        PROVIDER_SCOPES.ARTIST_SONGS: "Fetch top tracks and discography tracks for a TIDAL artist",
        PROVIDER_SCOPES.RECOMMENDATIONS: "Fetch TIDAL track recommendations seeded from Moosync listening history",
        PROVIDER_SCOPES.ANALYTICS: "Read local Moosync top artists and listening history to seed TIDAL recommendations",
        PROVIDER_SCOPES.PLAYBACK_DETAILS: "Resolve TIDAL Hi-Res Lossless DASH and Lossless/AAC BTS audio streams",
        PROVIDER_SCOPES.COVER_ART: "Fetch high-resolution TIDAL cover art for songs, albums, and artists",
        PROVIDER_SCOPES.LYRICS: "Fetch synced LRC and plain lyrics from TIDAL",
        PROVIDER_SCOPES.SONG_CONTEXT_MENU: "Add or remove TIDAL tracks from your Favorites",
        PROVIDER_SCOPES.PLAYLIST_CONTEXT_MENU: "Refresh cached TIDAL playlists",
    },
    version = "0.1.0",
    deps = all_crate_deps(),
)

rust_library(
    name = "url_parser_lib",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
    deps = ["@tidal_crates//:url"],
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [":url_parser_lib"],
)

rust_library(
    name = "matching_lib",
    srcs = ["src/matching.rs"],
    edition = "2024",
)

rust_test(
    name = "matching_test",
    srcs = ["tests/matching_test.rs"],
    edition = "2024",
    deps = [":matching_lib"],
)

rust_library(
    name = "pagination_lib",
    srcs = ["src/pagination.rs"],
    edition = "2024",
)

rust_test(
    name = "pagination_test",
    srcs = ["tests/pagination_test.rs"],
    edition = "2024",
    deps = [":pagination_lib"],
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
    name = "credentials_lib",
    srcs = ["src/credentials.rs"],
    edition = "2024",
    deps = [
        "@tidal_crates//:base64",
        "@tidal_crates//:serde",
    ],
)

rust_test(
    name = "credentials_test",
    srcs = ["tests/credentials_test.rs"],
    edition = "2024",
    deps = [":credentials_lib"],
)

test_suite(
    name = "unit_tests",
    tests = [
        ":credentials_test",
        ":matching_test",
        ":pagination_test",
        ":recommendations_helper_test",
        ":url_parser_test",
    ],
)

moounit_test(
    name = "test",
    srcs = ["test.py"],
    debug = True,
    extension = ":tidal",
)
