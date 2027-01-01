#!/usr/bin/env python3
"""Reproduce typed ORT API23 slot constants from the pinned official C header.

The official API is append-only. Version23 is checked by the Rust adapter before
access. Generated objects/binaries stay in an explicitly ignored working folder.
"""

import argparse
import hashlib
import pathlib
import subprocess
import urllib.request

HEAD_SHA = "71125e66180a991d65c9bdbad4aa20daaa1f7a48c7a5c0fa5f18f250ac839a02"
NAMES = [
    "CreateEnv",
    "CreateSessionOptions",
    "SetIntraOpNumThreads",
    "SetInterOpNumThreads",
    "SetSessionExecutionMode",
    "SetSessionGraphOptimizationLevel",
    "AddSessionConfigEntry",
    "CreateSessionFromArray",
    "CreateCpuMemoryInfo",
    "CreateTensorWithDataAsOrtValue",
    "Run",
    "GetErrorMessage",
    "ReleaseStatus",
    "ReleaseEnv",
    "ReleaseSession",
    "ReleaseSessionOptions",
    "ReleaseMemoryInfo",
    "ReleaseValue",
]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work", required=True, type=pathlib.Path)
    p.add_argument("--output", required=True, type=pathlib.Path)
    p.add_argument("--compiler", default="g++")
    a = p.parse_args()
    a.work.mkdir(parents=True, exist_ok=True)
    for name in ["onnxruntime_c_api.h", "onnxruntime_ep_c_api.h"]:
        file = a.work / name
        if not file.exists():
            file.write_bytes(
                urllib.request.urlopen(
                    "https://raw.githubusercontent.com/microsoft/onnxruntime/v1.23.2/include/onnxruntime/core/session/"
                    + name
                ).read()
            )
    assert (
        hashlib.sha256((a.work / "onnxruntime_c_api.h").read_bytes()).hexdigest()
        == HEAD_SHA
    )
    source = '#include "onnxruntime_c_api.h"\n#include <stddef.h>\n#include <stdio.h>\nint main(){\n'
    for name in NAMES:
        source += f'printf("pub const {name.upper()}: usize = %zu;\\n",offsetof(OrtApi,{name})/sizeof(void*));\n'
    source += "}\n"
    cpp = a.work / "indices.cpp"
    cpp.write_text(source)
    binary = a.work / "indices"
    subprocess.run(
        [a.compiler, "-std=c++17", "-I", str(a.work), str(cpp), "-o", str(binary)],
        check=True,
    )
    constants = subprocess.check_output([str(binary.resolve())]).decode()
    a.output.write_text(
        "// Generated from official ONNX Runtime1.23.2 OrtApi; pointer-slot offsets.\n// Copyright Microsoft Corporation; MIT. API version23 is checked before access.\n"
        + constants
    )


if __name__ == "__main__":
    main()
