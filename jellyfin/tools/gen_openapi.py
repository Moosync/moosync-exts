#!/usr/bin/env python3
"""Run openapi-generator-cli with WASI-compatible Rust reqwest api.mustache."""

import argparse
import pathlib
import subprocess
import tempfile
import zipfile

TEMPLATE_ENTRY = "rust/reqwest/api.mustache"

PATCH_REPLACEMENTS = [
    (
        "use tokio::fs::File as TokioFile;\n"
        "use tokio_util::codec::{BytesCodec, FramedRead};\n",
        "",
    ),
    (
        "/// struct for passing parameters to the method [`{{operationId}}`]\n"
        "#[derive(Clone, Debug)]\n",
        "/// struct for passing parameters to the method [`{{operationId}}`]\n"
        "#[derive(Clone, Debug, Default)]\n",
    ),
    (
        "    let file = TokioFile::open({{{vendorExtensions.x-rust-param-identifier}}}).await?;\n"
        "    let stream = FramedRead::new(file, BytesCodec::new());\n"
        "    req_builder = req_builder.body(reqwest::Body::wrap_stream(stream));",
        "    let bytes = std::fs::read({{{vendorExtensions.x-rust-param-identifier}}})?;\n"
        "    req_builder = req_builder.body(bytes);",
    ),
    (
        "        let file = TokioFile::open(param_value).await?;\n"
        "        let stream = FramedRead::new(file, BytesCodec::new());\n"
        "        req_builder = req_builder.body(reqwest::Body::wrap_stream(stream));",
        "        let bytes = std::fs::read(param_value)?;\n"
        "        req_builder = req_builder.body(bytes);",
    ),
]


def write_patched_template(jar_path: pathlib.Path, template_dir: pathlib.Path) -> None:
    with zipfile.ZipFile(jar_path, "r") as zf:
        template = zf.read(TEMPLATE_ENTRY).decode("utf-8")

    for old, new in PATCH_REPLACEMENTS:
        if old not in template:
            raise RuntimeError(
                f"Expected snippet not found in {TEMPLATE_ENTRY}:\n{old}"
            )
        template = template.replace(old, new, 1)

    target = template_dir / "reqwest" / "api.mustache"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(template, encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--java", required=True)
    parser.add_argument("--jar", required=True, type=pathlib.Path)
    parser.add_argument("--input", required=True, type=pathlib.Path)
    parser.add_argument("--output", required=True, type=pathlib.Path)
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="jf_openapi_tpl_") as tmp:
        template_dir = pathlib.Path(tmp)
        write_patched_template(args.jar, template_dir)

        cmd = [
            args.java,
            "-jar",
            str(args.jar),
            "generate",
            "-i",
            str(args.input),
            "-g",
            "rust",
            "-o",
            str(args.output),
            "-t",
            str(template_dir),
            "--type-mappings=UUID=String",
            "--additional-properties=packageName=jellyfin_openapi,library=reqwest,supportAsync=true,supportMiddleware=true,useSingleRequestParameter=true,useChrono=false,hideGenerationTimestamp=true,reqwestDefaultFeatures=json",
        ]
        result = subprocess.run(cmd, check=False, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        if result.returncode != 0:
            raise SystemExit(
                f"openapi-generator-cli failed ({result.returncode}):\n{result.stderr}"
            )


if __name__ == "__main__":
    main()
