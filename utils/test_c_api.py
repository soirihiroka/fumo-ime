#!/usr/bin/env python3
"""Build and exercise the optional standalone C ABI on the native host."""

from __future__ import annotations
import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "ime-engine/Cargo.toml"


def run(args: list[str]) -> None:
    subprocess.run(args, cwd=ROOT, check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    if sys.platform not in ("linux", "darwin"):
        parser.error("This host C compiler test currently supports Linux and macOS.")
    compiler = subprocess.check_output(["rustc", "-vV"], text=True)
    host = next(
        line.removeprefix("host: ")
        for line in compiler.splitlines()
        if line.startswith("host: ")
    )
    metadata_args = [
        "cargo",
        "metadata",
        "--manifest-path",
        str(MANIFEST),
        "--no-deps",
        "--format-version",
        "1",
    ]
    if args.offline:
        metadata_args.append("--offline")
    metadata = json.loads(subprocess.check_output(metadata_args, cwd=ROOT))
    common = [
        "--manifest-path",
        str(MANIFEST),
        "-p",
        "ime-engine",
        "--target",
        host,
        "--features",
        "c-api",
    ]
    if args.release:
        common.append("--release")
    if args.offline:
        common.append("--offline")
    run(["cargo", "build", *common])
    run(["cargo", "test", *common, "--test", "messagepack_ffi"])
    library_dir = (
        Path(metadata["target_directory"])
        / host
        / ("release" if args.release else "debug")
    )
    with tempfile.TemporaryDirectory(prefix="fumo-c-api-") as temporary:
        executable = Path(temporary) / "c_abi"
        run(
            [
                *shlex.split(os.environ.get("CC", "cc")),
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                str(ROOT / "ime-engine/tests/c_abi.c"),
                "-I",
                str(ROOT / "ime-engine/include"),
                "-L",
                str(library_dir),
                "-lime_engine",
                "-Wl,-rpath," + str(library_dir),
                "-o",
                str(executable),
            ]
        )
        run([str(executable)])
    print(
        "Standalone C ABI: MessagePack Rust boundary and linked C host fixture passed."
    )


if __name__ == "__main__":
    main()
