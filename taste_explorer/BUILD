load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

rust_library(
    name = "taste_explorer_core",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    crate_root = "src/lib.rs",
    edition = "2024",
    deps = [
        "@extensions_sdk//protos:songs_rs",
        "@taste_explorer_crates//:futures",
        "@taste_explorer_crates//:serde",
        "@taste_explorer_crates//:serde_json",
    ],
)

rust_extension(
    name = "taste_explorer",
    package_name = "app.moosync.taste_explorer",
    srcs = ["src/main.rs"],
    allowed_hosts = [
        {
            "hosts": [
                "api.listenbrainz.org",
                "labs.api.listenbrainz.org",
                "musicbrainz.org",
                "acousticbrainz.org",
            ],
            "justification": "Find similar songs, tags and audio features in open music databases",
        },
        {
            "hosts": ["itunes.apple.com"],
            "justification": "Look up missing genres of songs in recommended and saved playlists",
        },
    ],
    display_name = "Taste Explorer",
    scopes = {
        PROVIDER_SCOPES.RECOMMENDATIONS: "Generate Explore and Autoplay song recommendations from your listening profile",
        PROVIDER_SCOPES.PLAYLISTS: "Expose time-of-day Taste Mix playlists",
        PROVIDER_SCOPES.PLAYLIST_SONGS: "Generate tracks inside Taste Mix playlists",
        PROVIDER_SCOPES.SMART_PLAYLIST: "Generate dynamic Smart Playlist tracks from mood, genre, language, and seed songs",
        PROVIDER_SCOPES.ANALYTICS: "Read listening history to build your local taste profile",
        PROVIDER_SCOPES.PLAYER_DATA_EVENTS: "Track recent session songs to keep recommendations context-aware",
        PROVIDER_SCOPES.DATABASE_SONG_EVENTS: "Refresh cached taste profiles when library songs change",
        PROVIDER_SCOPES.DATABASE_PLAYLIST_EVENTS: "Refresh cached taste profiles when library playlists change",
    },
    version = "3.0.0",
    deps = [
        ":taste_explorer_core",
    ],
)

rust_test(
    name = "taste_explorer_core_test",
    crate = ":taste_explorer_core",
    deps = ["@taste_explorer_crates//:rstest"],
)
