"""Build the pinned MIT rwkv.cpp CPU runtime for one Android ABI."""

from __future__ import annotations

import argparse
from pathlib import Path
import shutil
import subprocess


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "build", "ndk", "output"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--abi", choices=("arm64-v8a", "x86_64"), required=True)
    args = parser.parse_args()
    subprocess.run(
        [
            "cmake",
            "-S",
            str(args.source),
            "-B",
            str(args.build),
            f"-DCMAKE_TOOLCHAIN_FILE={args.ndk}/build/cmake/android.toolchain.cmake",
            f"-DANDROID_ABI={args.abi}",
            "-DANDROID_PLATFORM=android-34",
            "-DANDROID_STL=c++_static",
            "-DCMAKE_BUILD_TYPE=Release",
            "-DRWKV_STANDALONE=ON",
            "-DGGML_OPENMP=OFF",
            "-DGGML_BUILD_TESTS=OFF",
            "-DGGML_BUILD_EXAMPLES=OFF",
        ],
        check=True,
    )
    subprocess.run(
        ["cmake", "--build", str(args.build), "--target", "rwkv", "--parallel", "4"],
        check=True,
    )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(args.build / "librwkv.so", args.output)


if __name__ == "__main__":
    main()
