"""Download, verify, and prepare the optional offline multilingual predictor.

Requires cmake, curl and uv. --device SERIAL also installs the model into the
debug app's private no-backup directory. No model is included in the APK.
"""

from __future__ import annotations

import argparse
import ast
import ctypes
import hashlib
import struct
import subprocess
from pathlib import Path

from android_tools import device_session

ROOT = Path(__file__).resolve().parents[1]
MODEL = "rwkv7-g1d-0.1b-20260129-ctx8192.pth"
REVISION = "c4a3198d18e5238a66e37974ffd828cfa18a9c62"
MODEL_HASH = "e10d7b1930c2644c5c6b194444774d6d82ec8212a78763493149de09aac7d83f"
VOCAB_HASH = "e6dee3d4e31b4d5c40ac99508ac6c701ceef4bed681bf2167ce9a908552bca89"
QUANTIZED_HASH = "7936163a8d12620ac067ec8265590f94b00a4ceeb3452513ee3c15191c10142a"
PACKAGE = "org.furrysoftwarefoundation.fumokeyboard"


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def download(url: str, path: Path, expected: str) -> None:
    if path.is_file() and digest(path) == expected:
        return
    partial = path.with_suffix(path.suffix + ".part")
    subprocess.run(
        ["curl", "--fail", "--location", "--retry", "3", "--output", str(partial), url],
        check=True,
    )
    if digest(partial) != expected:
        partial.unlink()
        raise ValueError(f"Checksum mismatch: {path.name}")
    partial.replace(path)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, default=ROOT / "models/prediction")
    parser.add_argument("--device", help="adb serial for the installed debug app")
    args = parser.parse_args()
    directory = args.directory.resolve()
    directory.mkdir(parents=True, exist_ok=True)
    model = directory / MODEL
    download(
        f"https://huggingface.co/BlinkDL/rwkv7-g1/resolve/{REVISION}/{MODEL}",
        model,
        MODEL_HASH,
    )
    vocab = directory / "vocab.txt"
    download(
        "https://raw.githubusercontent.com/RWKV/rwkv.cpp/14663c83b6aba4885a47c1fba91204efc74a49d3/python/rwkv_cpp/rwkv_vocab_v20230424.txt",
        vocab,
        VOCAB_HASH,
    )
    quantized = directory / "rwkv7-g1d-0.1b-q5_1.bin"
    if not quantized.is_file() or digest(quantized) != QUANTIZED_HASH:
        environment = directory / ".venv"
        python = environment / "bin/python"
        if not python.exists():
            subprocess.run(
                ["uv", "venv", "--python", "3.12", str(environment)], check=True
            )
            subprocess.run(
                [
                    "uv",
                    "pip",
                    "install",
                    "--python",
                    str(python),
                    "torch==2.15.0+cpu",
                    "numpy",
                    "--index-url",
                    "https://download.pytorch.org/whl/cpu",
                ],
                check=True,
            )
        fp16 = directory / "rwkv7-g1d-0.1b-fp16.bin"
        subprocess.run(
            [
                str(python),
                str(ROOT / "utils/prediction/convert.py"),
                str(model),
                str(fp16),
                "FP16",
            ],
            check=True,
        )
        source = ROOT / "android/ime-bridge/src/main/cpp/rwkv"
        build = directory / "runtime-host"
        subprocess.run(
            [
                "cmake",
                "-S",
                str(source),
                "-B",
                str(build),
                "-DRWKV_STANDALONE=ON",
                "-DRWKV_NATIVE=ON",
                "-DGGML_OPENMP=OFF",
                "-DGGML_BUILD_TESTS=OFF",
                "-DGGML_BUILD_EXAMPLES=OFF",
                "-DCMAKE_BUILD_TYPE=Release",
            ],
            check=True,
        )
        subprocess.run(
            ["cmake", "--build", str(build), "--target", "rwkv", "--parallel", "4"],
            check=True,
        )
        library = ctypes.CDLL(str(build / "librwkv.so"))
        library.rwkv_quantize_model_file.argtypes = [ctypes.c_char_p] * 3
        library.rwkv_quantize_model_file.restype = ctypes.c_bool
        if not library.rwkv_quantize_model_file(bytes(fp16), bytes(quantized), b"Q5_1"):
            raise RuntimeError("Prediction quantization failed")
        if digest(quantized) != QUANTIZED_HASH:
            raise ValueError("Converted model checksum mismatch")
    tokenizer = directory / "tokenizer.bin"
    entries = []
    for line in vocab.read_text().splitlines():
        index = int(line[: line.index(" ")])
        token = ast.literal_eval(line[line.index(" ") : line.rindex(" ")])
        token = token.encode("utf-8") if isinstance(token, str) else token
        if len(token) != int(line[line.rindex(" ") :]):
            raise ValueError("Invalid tokenizer entry")
        entries.append((index, token))
    with tokenizer.open("wb") as stream:
        stream.write(b"RWKVTOK1" + struct.pack("<I", len(entries)))
        for index, token in entries:
            stream.write(struct.pack("<II", index, len(token)) + token)
    if args.device:
        with device_session(args.device) as adb:
            subprocess.run(
                adb
                + ["shell", "run-as", PACKAGE, "mkdir", "-p", "no_backup/prediction"],
                check=True,
            )
            for source, name in [(quantized, "rwkv.bin"), (tokenizer, "tokenizer.bin")]:
                # Stream directly to private storage; no world-readable model copy.
                with source.open("rb") as stream:
                    subprocess.run(
                        adb
                        + [
                            "shell",
                            f"run-as {PACKAGE} sh -c 'cat > no_backup/prediction/{name}.part'",
                        ],
                        stdin=stream,
                        check=True,
                    )
                subprocess.run(
                    adb
                    + [
                        "shell",
                        "run-as",
                        PACKAGE,
                        "mv",
                        f"no_backup/prediction/{name}.part",
                        f"no_backup/prediction/{name}",
                    ],
                    check=True,
                )
    print(
        f"Verified offline predictor: {quantized}\nLicense: Apache-2.0 weights; MIT runtime"
    )


if __name__ == "__main__":
    main()
