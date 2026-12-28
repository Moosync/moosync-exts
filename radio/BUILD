load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

rust_extension(
    name = "radio",
    package_name = "app.moosync.radio",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = [
        "*.api.radio-browser.info",
        "api.radio-browser.info",
    ],
    scopes = [
        PROVIDER_SCOPES.SEARCH,
    ],
    display_name = "Radio",
    edition = "2024",
    icon = "assets/icon.png",
    version = "0.0.2",
    deps = [
        "@radio_crates//:futures",
        "@radio_crates//:radiobrowser",
        "@radio_crates//:regex",
    ],
)

moounit_test(
    name = "test",
    srcs = ["test.py"],
    debug = True,
    extension = ":radio",
)

rust_library(
    name = "url_parser",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [":url_parser"],
)
