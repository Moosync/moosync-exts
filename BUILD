load("//tools/dev_registry:dev_registry.bzl", "dev_registry")
load("//tools:registry_manifest.bzl", "registry_manifest")

package(default_visibility = ["//visibility:public"])

exports_files(glob(["*.asc"], allow_empty = True))

filegroup(
    name = "all",
    srcs = [
        "//bandcamp",
        "//cover_art",
        "//discord",
        "//jellyfin",
        "//koel",
        "//lastfm",
        "//lyrics",
        "//radio",
        "//soundcloud",
        "//spotify",
        "//subsonic",
        "//tidal",
        "//youtube_js",
    ],
)

registry_manifest(
    name = "manifest",
    srcs = [":all"],
    out = "manifest.pb",
)

dev_registry(
    name = "dev_registry",
    extensions = [
        "//bandcamp",
        "//cover_art",
        "//discord",
        "//jellyfin",
        "//koel",
        "//lastfm",
        "//lyrics",
        "//radio",
        "//soundcloud",
        "//spotify",
        "//subsonic",
        "//tidal",
        "//youtube_js",
    ],
)
