#!/usr/bin/env python3
"""Build pinned Moonshine with ORT's real QNN plugin API; no model conversion.

All downloaded/extracted/build artifacts live in the caller's ignored build/cache
directories. The application packages one full ORT, shared by speech and gesture.
"""

from __future__ import annotations

import argparse
import fcntl
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT / "android/ime-bridge/src/main/cpp/moonshine"
MOONSHINE_REVISION = "d8d8fa29d05ca67441a7719e70099f9f48917a93"
ARTIFACTS = {
    "moonshine.tar.gz": (
        f"https://codeload.github.com/moonshine-ai/moonshine/tar.gz/{MOONSHINE_REVISION}",
        "857f04ed504d24e5b3fff4a0ce7066d57429a30d54714d39a587aa15e950ff30",
    ),
    "onnxruntime-android-1.29.0.aar": (
        "https://repo.maven.apache.org/maven2/com/microsoft/onnxruntime/onnxruntime-android/1.29.0/onnxruntime-android-1.29.0.aar",
        "e97540ca78fe36f6fe2013f82843414fb843b6c7681fb04644cba5e1406662dd",
    ),
}


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def fetch(cache: Path, name: str) -> Path:
    url, expected = ARTIFACTS[name]
    path = cache / name
    if path.is_file() and digest(path) == expected:
        return path
    temporary = path.with_suffix(path.suffix + ".partial")
    request = urllib.request.Request(
        url, headers={"User-Agent": "fumo-keyboard-build/1.0"}
    )
    with (
        urllib.request.urlopen(request, timeout=120) as response,
        temporary.open("wb") as output,
    ):
        shutil.copyfileobj(response, output)
    if digest(temporary) != expected:
        temporary.unlink()
        raise RuntimeError(f"SHA256 mismatch downloading {url}")
    temporary.replace(path)
    return path


def replace_once(text: str, before: str, after: str) -> str:
    if text.count(before) != 1:
        raise RuntimeError(
            f"Pinned source patch expected exactly one occurrence: {before[:100]!r}"
        )
    return text.replace(before, after, 1)


def write_changed(path: Path, data: bytes) -> None:
    """Retain source timestamps, so a provider edit does not rebuild upstream."""
    if path.is_file() and path.read_bytes() == data:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def patch_model(text: str, streaming: bool) -> str:
    text = replace_once(
        text, '#include "ort-utils.h"', '#include "ort-utils.h"\n#include "fumo-qnn.h"'
    )
    before = """  ort_configure_execution_providers(ort_api, ort_session_options,
                                    ort_provider_names, coreml_cache_dir);"""
    allocators = (
        "delete ort_allocator;"
        if streaming
        else "delete ort_session_allocator;\n    delete ort_string_allocator;"
    )
    after = """  try {
    fumo_configure_execution_providers(ort_api, ort_env, ort_session_options,
                                        ort_provider_names, coreml_cache_dir);
  } catch (...) {
    ALLOCATORS
    ort_api->ReleaseSessionOptions(ort_session_options);
    ort_api->ReleaseMemoryInfo(ort_memory_info);
    ort_api->ReleaseEnv(ort_env);
    throw;
  }""".replace("ALLOCATORS", allocators)
    text = replace_once(text, before, after)
    if streaming:
        text = replace_once(
            text,
            '#include "fumo-qnn.h"',
            '#include "fumo-qnn.h"\n#include "fumo-qnn-encoder.h"',
        )
        text = replace_once(
            text,
            "                                        ort_provider_names, coreml_cache_dir);",
            "                                        ort_provider_names, coreml_cache_dir);\n"
            "    fumo_qnn_encoder = fumo_qnn_encoder_create(ort_api, ort_env, ort_memory_info,\n"
            "        fumo_qnn_is_requested(ort_api, ort_session_options));",
        )
        text = replace_once(
            text,
            "MoonshineStreamingModel::~MoonshineStreamingModel() {",
            "MoonshineStreamingModel::~MoonshineStreamingModel() {\n"
            "  fumo_qnn_encoder_destroy(fumo_qnn_encoder);\n  fumo_qnn_encoder = nullptr;",
        )
        call = "ORT_RUN(ort_api, encoder_session, enc_input_names, &features_tensor, 1,\n              enc_output_names, 1, enc_outputs)"
        text = replace_once(
            text,
            call,
            "(fumo_qnn_encoder\n"
            "          ? fumo_qnn_encoder_run(fumo_qnn_encoder, ort_api, encoder_session,\n"
            "                                 features_tensor, &enc_outputs[0])\n"
            "          : " + call + ")",
        )
    # Plugin factories belong to OrtEnv: all sessions/allocators must be released
    # before their environment unloads the provider. CPU also benefits from this
    # correct ownership order; no inference/preprocessing code changes.
    name = "MoonshineStreamingModel" if streaming else "MoonshineModel"
    begin = text.index(f"{name}::~{name}() {{")
    end = text.index("\n}\n", begin)
    destructor = text[begin:end]
    destructor = replace_once(destructor, "  ort_api->ReleaseEnv(ort_env);\n", "")
    destructor = replace_once(
        destructor, "  ort_api->ReleaseMemoryInfo(ort_memory_info);\n", ""
    )
    destructor = replace_once(
        destructor, "  ort_api->ReleaseSessionOptions(ort_session_options);\n", ""
    )
    text = (
        text[:begin]
        + destructor
        + "\n  ort_api->ReleaseSessionOptions(ort_session_options);"
        "\n  ort_api->ReleaseMemoryInfo(ort_memory_info);\n  ort_api->ReleaseEnv(ort_env);"
        + text[end:]
    )
    return text


def patch_transcriber_constructor(text: str) -> str:
    """Release raw model owners if the pinned constructor body throws.

    This must be an in-body handler: a constructor function-try-block runs
    after members (including options.model_files' borrowed backing bytes) have
    unwound, and the Transcriber destructor is not called on failed construction.
    """
    opening = """Transcriber::Transcriber(const TranscriberOptions &options)
    : stt_model(nullptr),
      streaming_model(nullptr),
      speaker_diarizer(nullptr),
      next_stream_id(1) {
"""
    ending = """\n}

std::vector<std::string> Transcriber::keyterms_from_context(
"""
    first_statement = "  this->options = options;\n"
    text = replace_once(
        text, opening + first_statement, opening + "  try {\n" + first_statement
    )
    cleanup = """
  } catch (...) {
    // Members are still alive here, so model-owned ORT sessions can release
    // borrowed buffers before options.model_files is destroyed by unwinding.
    delete this->stt_model;
    this->stt_model = nullptr;
    delete this->streaming_model;
    this->streaming_model = nullptr;
    delete this->speaker_diarizer;
    this->speaker_diarizer = nullptr;
    delete this->spelling_model;
    this->spelling_model = nullptr;
    throw;
  }
"""
    return replace_once(text, ending, cleanup + ending)


def prepare(cache: Path) -> tuple[Path, Path]:
    cache.mkdir(parents=True, exist_ok=True)
    # Debug/release and ABI jobs share source preparation, not CMake build trees.
    with (cache / "source.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        archive = fetch(cache, "moonshine.tar.gz")
        ort = fetch(cache, "onnxruntime-android-1.29.0.aar")
        source = cache / "source"
        stamp = source / ".fumo-source-revision"
        wanted = MOONSHINE_REVISION + ":" + ARTIFACTS["moonshine.tar.gz"][1]
        originals = [
            "core/moonshine-model.cpp",
            "core/moonshine-streaming-model.cpp",
            "core/moonshine-streaming-model.h",
            "core/transcriber.h",
            "core/moonshine-c-api.cpp",
            "core/ort-utils/ort-utils.cpp",
            "core/CMakeLists.txt",
            "core/transcriber.cpp",
        ]
        if not stamp.is_file() or stamp.read_text() != wanted:
            shutil.rmtree(source, ignore_errors=True)
            source.mkdir()
            prefix = f"moonshine-{MOONSHINE_REVISION}/"
            with tarfile.open(archive) as tar:
                for member in tar:
                    if member.name.rstrip("/") == prefix.rstrip("/"):
                        continue
                    if not member.name.startswith(prefix):
                        raise RuntimeError("Unexpected source archive root")
                    relative = member.name[len(prefix) :]
                    if not relative:
                        continue
                    if not relative.startswith(
                        ("core/", "language-bindings/android/moonshine-jni/")
                    ) and relative not in ("LICENSE", "README.md"):
                        continue
                    if relative.startswith("core/third-party/onnxruntime/lib/"):
                        continue
                    if not (member.isfile() or member.isdir()):
                        continue
                    member.name = relative
                    tar.extract(member, source, filter="data")
            for relative in originals:
                write_changed(
                    source / ".fumo-original" / relative,
                    (source / relative).read_bytes(),
                )
            stamp.write_text(wanted)
        # Upgrade an existing cache from before a new pinned patch was added.
        # Recover originals from the verified archive, never from an already
        # patched working tree (which could accumulate handlers on every build).
        missing = [
            relative
            for relative in originals
            if not (source / ".fumo-original" / relative).is_file()
        ]
        if missing:
            with tarfile.open(archive) as tar:
                for relative in missing:
                    member = tar.extractfile(
                        f"moonshine-{MOONSHINE_REVISION}/{relative}"
                    )
                    if member is None:
                        raise RuntimeError(f"Missing pinned source: {relative}")
                    with member:
                        write_changed(
                            source / ".fumo-original" / relative, member.read()
                        )
        core = source / "core"
        original = (source / ".fumo-original/core/transcriber.cpp").read_text()
        patched = patch_transcriber_constructor(original)
        patched = replace_once(
            patched,
            '#include "transcriber.h"',
            '#include "transcriber.h"\n#include "fumo-qnn-encoder.h"',
        )
        patched += """\n
FumoQnnEncoderStats Transcriber::fumo_qnn_stats() {
  std::lock_guard<std::mutex> lock(streaming_model_mutex);
  return streaming_model ? fumo_qnn_encoder_stats(streaming_model->fumo_qnn_encoder)
                         : FumoQnnEncoderStats{};
}
"""
        write_changed(core / "transcriber.cpp", patched.encode())
        header = (source / ".fumo-original/core/transcriber.h").read_text()
        header = replace_once(
            header,
            '#include "word-alignment.h"',
            '#include "word-alignment.h"\n\nstruct FumoQnnEncoderStats;',
        )
        header = replace_once(
            header,
            "  ~Transcriber();",
            "  ~Transcriber();\n  FumoQnnEncoderStats fumo_qnn_stats();",
        )
        write_changed(core / "transcriber.h", header.encode())
        header = (
            source / ".fumo-original/core/moonshine-streaming-model.h"
        ).read_text()
        header = replace_once(
            header,
            "struct MoonshineStreamingModel {",
            "struct FumoQnnEncoder;\n\nstruct MoonshineStreamingModel {",
        )
        header = replace_once(
            header,
            "  OrtSession *encoder_session;",
            "  OrtSession *encoder_session;\n  FumoQnnEncoder *fumo_qnn_encoder = nullptr;",
        )
        write_changed(core / "moonshine-streaming-model.h", header.encode())
        c_api = (source / ".fumo-original/core/moonshine-c-api.cpp").read_text()
        c_api = replace_once(
            c_api,
            '#include "moonshine-c-api.h"',
            '#include "moonshine-c-api.h"\n#include "fumo-qnn-encoder.h"',
        )
        c_api += """\n
extern "C" MOONSHINE_EXPORT int32_t fumo_qnn_transcriber_stats(int32_t handle, FumoQnnEncoderStats *stats) {
  if (!stats) return MOONSHINE_ERROR_INVALID_ARGUMENT;
  std::shared_ptr<Transcriber> transcriber;
  RESOLVE_TRANSCRIBER_HANDLE(handle, transcriber);
  try { *stats = transcriber->fumo_qnn_stats(); return MOONSHINE_ERROR_NONE; }
  catch (...) { return MOONSHINE_ERROR_UNKNOWN; }
}
"""
        write_changed(core / "moonshine-c-api.cpp", c_api.encode())
        for filename, streaming in [
            ("moonshine-model.cpp", False),
            ("moonshine-streaming-model.cpp", True),
        ]:
            original = (source / ".fumo-original/core" / filename).read_text()
            write_changed(core / filename, patch_model(original, streaming).encode())
        text = (source / ".fumo-original/core/ort-utils/ort-utils.cpp").read_text()
        text = replace_once(
            text,
            '#include "ort-utils.h"',
            '#include "ort-utils.h"\n#include "../fumo-qnn.h"',
        )
        expected = text.count("ort_api->CreateSessionFromArray(")
        if expected != 3:
            raise RuntimeError(
                f"Pinned ORT wrapper changed: expected 3 array loaders, got {expected}"
            )
        write_changed(
            core / "ort-utils/ort-utils.cpp",
            text.replace(
                "ort_api->CreateSessionFromArray(",
                "fumo_create_session_from_array(ort_api, ",
            ).encode(),
        )
        cmake = (source / ".fumo-original/core/CMakeLists.txt").read_text()
        write_changed(
            core / "CMakeLists.txt",
            replace_once(
                cmake,
                "set(MOONSHINE_SRC_FILES\n",
                "set(MOONSHINE_SRC_FILES\n    fumo-qnn.cpp\n    fumo-qnn-encoder.cpp\n    fumo-qnn-cache.cpp\n",
            ).encode(),
        )
        for path in NATIVE.glob("fumo-qnn*"):
            if path.suffix not in (".h", ".cpp"):
                continue
            write_changed(core / path.name, path.read_bytes())
        with zipfile.ZipFile(ort) as package:
            for entry in package.infolist():
                if entry.filename.startswith("headers/") and not entry.is_dir():
                    target = (
                        core
                        / "third-party/onnxruntime/include"
                        / Path(entry.filename).name
                    )
                    write_changed(target, package.read(entry))
            for abi, upstream in [("arm64-v8a", "arm64"), ("x86_64", "x86_64")]:
                target = (
                    core
                    / "third-party/onnxruntime/lib/android"
                    / upstream
                    / "libonnxruntime.so"
                )
                write_changed(target, package.read(f"jni/{abi}/libonnxruntime.so"))
        return source, ort


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--build", type=Path, required=True)
    parser.add_argument("--ndk", type=Path, required=True)
    parser.add_argument("--abi", choices=["arm64-v8a", "x86_64"], required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--prepare-only", action="store_true")
    args = parser.parse_args()
    source, _ = prepare(args.cache.resolve())
    if args.prepare_only:
        print(source)
        return
    subprocess.run(
        [
            "cmake",
            "-S",
            str(source / "core"),
            "-B",
            str(args.build),
            "-G",
            "Ninja",
            f"-DCMAKE_TOOLCHAIN_FILE={args.ndk}/build/cmake/android.toolchain.cmake",
            f"-DANDROID_ABI={args.abi}",
            "-DANDROID_PLATFORM=android-34",
            "-DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON",
            "-DANDROID_STL=c++_static",
            "-DCMAKE_BUILD_TYPE=Release",
            "-DMOONSHINE_TTS_BUILD_ONNX=ON",
        ],
        check=True,
    )
    subprocess.run(
        [
            "cmake",
            "--build",
            str(args.build),
            "--target",
            "moonshine",
            "moonshine-jni",
            "--parallel",
            str(args.jobs),
        ],
        check=True,
    )
    args.output.mkdir(parents=True, exist_ok=True)
    strip_tools = list(args.ndk.glob("toolchains/llvm/prebuilt/*/bin/llvm-strip"))
    if len(strip_tools) != 1:
        raise RuntimeError(f"Expected one NDK llvm-strip, found {strip_tools}")
    for name in ["libmoonshine.so", "libmoonshine-jni.so"]:
        matches = list(args.build.rglob(name))
        if len(matches) != 1:
            raise RuntimeError(f"Expected exactly one built {name}, found {matches}")
        # Keep the original CMake binary/build-id for debugging. Packaging sees
        # the same stripped bytes AGP would otherwise produce after several
        # unnecessary copies of the much larger DWARF-bearing source binary.
        temporary = args.output / (name + ".strip")
        try:
            subprocess.run(
                [
                    str(strip_tools[0]),
                    "--strip-unneeded",
                    "-o",
                    str(temporary),
                    str(matches[0]),
                ],
                check=True,
            )
            write_changed(args.output / name, temporary.read_bytes())
        finally:
            temporary.unlink(missing_ok=True)
    receipt = {
        "moonshine": MOONSHINE_REVISION,
        "onnxruntime": "1.29.0",
        "abi": args.abi,
        "files": {
            name: digest(args.output / name)
            for name in ["libmoonshine.so", "libmoonshine-jni.so"]
        },
    }
    (args.build / "fumo-moonshine-build.json").write_text(
        json.dumps(receipt, indent=2) + "\n"
    )


if __name__ == "__main__":
    main()
