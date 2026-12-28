load("@bandcamp_crates//:defs.bzl", "all_crate_deps")
load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

rust_extension(
    name = "bandcamp",
    package_name = "app.moosync.bandcamp",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = {
        "bandcamp.com": "Search catalog, fetch mobile metadata, discover recommendations, and access authenticated fan library",
        "*.bandcamp.com": "Resolve artist, album, and track pages and extract artist-authored lyrics",
        "*.bcbits.com": "Fetch Bandcamp artwork and validate audio stream URLs",
    },
    display_name = "Bandcamp",
    edition = "2024",
    icon = "assets/icon.png",
    scopes = {
        PROVIDER_SCOPES.ACCOUNTS: "Optional Bandcamp fan login to access collection, wishlist, followed artists, and full purchased streams",
        PROVIDER_SCOPES.SEARCH: "Search tracks, albums, and artists and resolve Bandcamp URLs",
        PROVIDER_SCOPES.PLAYLISTS: "Expose virtual playlists for Bandcamp Collection, Wishlist, and Followed Artists",
        PROVIDER_SCOPES.PLAYLIST_SONGS: "Fetch tracks inside your Bandcamp Collection, Wishlist, and Followed Artists feed",
        PROVIDER_SCOPES.ALBUM_SONGS: "Fetch tracks belonging to a Bandcamp album",
        PROVIDER_SCOPES.ARTIST_SONGS: "Fetch discography tracks for a Bandcamp artist",
        PROVIDER_SCOPES.RECOMMENDATIONS: "Fetch Bandcamp Discover recommendations seeded from Moosync listening history",
        PROVIDER_SCOPES.ANALYTICS: "Read local Moosync top genres and listening history to seed Bandcamp Discover recommendations",
        PROVIDER_SCOPES.PLAYBACK_DETAILS: "Resolve Bandcamp streaming audio URLs for playback",
        PROVIDER_SCOPES.COVER_ART: "Fetch high-resolution Bandcamp artwork for songs, albums, and artists",
        PROVIDER_SCOPES.LYRICS: "Fetch artist-authored track lyrics from Bandcamp releases",
        PROVIDER_SCOPES.SONG_CONTEXT_MENU: "Add or remove Bandcamp tracks from your Wishlist",
        PROVIDER_SCOPES.PLAYLIST_CONTEXT_MENU: "Refresh cached Bandcamp collection and wishlist playlists",
    },
    version = "0.1.1",
    webview_keys = [
        {
            "storage": "cookie",
            "origin": "https://bandcamp.com",
            "key": "identity",
            "justification": "Authenticate with Bandcamp to access your fan collection, wishlist, followed artists, and full purchased streams",
        },
    ],
    deps = all_crate_deps(),
)

rust_library(
    name = "url_parser_lib",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
    deps = ["@bandcamp_crates//:url"],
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
    name = "lyrics_parser_lib",
    srcs = ["src/lyrics_parser.rs"],
    edition = "2024",
    deps = [
        "@bandcamp_crates//:scraper",
        "@bandcamp_crates//:serde_json",
    ],
)

rust_test(
    name = "lyrics_test",
    srcs = ["tests/lyrics_test.rs"],
    edition = "2024",
    deps = [":lyrics_parser_lib"],
)

test_suite(
    name = "unit_tests",
    tests = [
        ":lyrics_test",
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
    extension = ":bandcamp",
)
