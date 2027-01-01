load("//tools/dev_registry:dev_registry.bzl", "dev_registry")
load("//tools:registry_manifest.bzl", "registry_manifest")

package(default_visibility = ["//visibility:public"])

exports_files(glob(["*.asc"], allow_empty = True))

EXTENSIONS = [
    "//apple_music",
    "//bandcamp",
    "//cover_art",
    "//discord",
    "//jellyfin",
    "//koel",
    "//lastfm",
    "//lyrics",
    "//playlist_cache",
    "//radio",
    "//soundcloud",
    "//spotify",
    "//spotify_free",
    "//subsonic",
    "//taste_explorer",
    "//tidal",
    "//youtube_js",
]

filegroup(
    name = "all",
    srcs = EXTENSIONS,
)

registry_manifest(
    name = "manifest",
    srcs = [":all"],
    out = "manifest.pb",
)

dev_registry(
    name = "dev_registry",
    extensions = EXTENSIONS,
)
