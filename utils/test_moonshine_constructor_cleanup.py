"""Exercise the actual pinned-source constructor patch without Android/Gradle.

The standalone C++ fixture needs a host C++20 compiler. If the pinned Moonshine
cache is available, also verify the actual archived source and syntax-check its
patched translation unit. No downloads, native builds, models, or devices.
"""

from pathlib import Path
import io
import os
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import build_moonshine as build

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "utils/fixtures/moonshine_constructor_cleanup.cpp"
CACHE = ROOT / "android/ime-bridge/build/moonshine-source"


class MoonshineConstructorCleanupTest(unittest.TestCase):
    def setUp(self):
        self.scratch = ROOT / "android/build/moonshine-constructor-tests"
        self.scratch.mkdir(parents=True, exist_ok=True)

    def test_compiled_failure_cleanup_and_unchanged_success(self):
        compiler = shutil.which(os.environ.get("CXX", "c++"))
        if compiler is None:
            self.skipTest("A host C++20 compiler is required")
        with tempfile.TemporaryDirectory(dir=self.scratch) as directory:
            work = Path(directory)
            source, executable = work / "fixture.cpp", work / "fixture"
            source.write_text(build.patch_transcriber_constructor(FIXTURE.read_text()))
            subprocess.run(
                [
                    compiler,
                    "-std=c++20",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-O1",
                    "-g",
                    str(source),
                    "-o",
                    str(executable),
                ],
                check=True,
                capture_output=True,
                text=True,
                timeout=60,
            )
            subprocess.run(
                [str(executable)],
                check=True,
                capture_output=True,
                text=True,
                timeout=10,
            )

    def test_patch_requires_exact_pinned_anchors_and_cannot_accumulate(self):
        original = FIXTURE.read_text()
        patched = build.patch_transcriber_constructor(original)
        self.assertEqual(patched.count("  } catch (...) {"), 1)
        self.assertNotIn("this->~Transcriber", patched)
        for changed in [
            original.replace("next_stream_id(1)", "next_stream_id(2)"),
            original.replace("  this->options = options;", "  // changed"),
            original.replace("Transcriber::keyterms_from_context(\n", "changed(\n"),
            original + original,
            patched,
        ]:
            with self.subTest(changed=changed[:45]):
                with self.assertRaisesRegex(RuntimeError, "Pinned source patch"):
                    build.patch_transcriber_constructor(changed)

    def test_existing_cache_recovers_unmodified_original_before_patching(self):
        """A cache predating this patch must not snapshot its working copy."""
        with tempfile.TemporaryDirectory(dir=self.scratch) as directory:
            cache = Path(directory)
            source = cache / "source"
            originals = {
                "core/moonshine-model.cpp": "non-streaming model",
                "core/moonshine-streaming-model.cpp": "streaming model",
                "core/moonshine-streaming-model.h": "struct MoonshineStreamingModel {\n  OrtSession *encoder_session;\n};\n",
                "core/transcriber.h": '#include "word-alignment.h"\n  ~Transcriber();\n',
                "core/moonshine-c-api.cpp": '#include "moonshine-c-api.h"\n',
                "core/ort-utils/ort-utils.cpp": "ort_api->CreateSessionFromArray(\n" * 3
                + '#include "ort-utils.h"',
                "core/CMakeLists.txt": "set(MOONSHINE_SRC_FILES\n)",
                "core/transcriber.cpp": '#include "transcriber.h"\n'
                + FIXTURE.read_text(),
            }
            archive, ort = cache / "source.tar.gz", cache / "ort.aar"
            with tarfile.open(archive, "w:gz") as tar:
                for relative, text in originals.items():
                    info = tarfile.TarInfo(
                        f"moonshine-{build.MOONSHINE_REVISION}/{relative}"
                    )
                    data = text.encode()
                    info.size = len(data)
                    tar.addfile(info, io.BytesIO(data))
                    if relative != "core/transcriber.cpp":
                        path = source / ".fumo-original" / relative
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_text(text)
            with zipfile.ZipFile(ort, "w") as package:
                for abi in ["arm64-v8a", "x86_64"]:
                    package.writestr(f"jni/{abi}/libonnxruntime.so", b"test-only")
            (source / ".fumo-source-revision").write_text(
                build.MOONSHINE_REVISION + ":" + build.ARTIFACTS["moonshine.tar.gz"][1]
            )
            working = source / "core/transcriber.cpp"
            working.parent.mkdir(parents=True, exist_ok=True)
            working.write_text("never snapshot this already-modified working copy")
            with (
                patch.object(
                    build,
                    "fetch",
                    side_effect=lambda _, name: (
                        archive if name == "moonshine.tar.gz" else ort
                    ),
                ),
                patch.object(build, "patch_model", side_effect=lambda text, _: text),
            ):
                build.prepare(cache)
                first = working.read_bytes()
                first_mtime = working.stat().st_mtime_ns
                build.prepare(cache)
            self.assertEqual(
                (source / ".fumo-original/core/transcriber.cpp").read_text(),
                originals["core/transcriber.cpp"],
            )
            # Independent routing hooks add an include and a stats accessor;
            # the constructor wrapper itself must remain byte-for-byte intact.
            self.assertIn(
                build.patch_transcriber_constructor(FIXTURE.read_text()).encode(), first
            )
            self.assertEqual(working.read_bytes(), first)
            self.assertEqual(working.stat().st_mtime_ns, first_mtime)

    def test_actual_pinned_upstream_source_is_preserved_and_compiles(self):
        archive = CACHE / "moonshine.tar.gz"
        core = CACHE / "source/core"
        if not archive.is_file() or not (core / "transcriber.h").is_file():
            self.skipTest("The pinned upstream source cache is not present")
        self.assertEqual(build.digest(archive), build.ARTIFACTS["moonshine.tar.gz"][1])
        with tarfile.open(archive) as tar:
            with tar.extractfile(
                f"moonshine-{build.MOONSHINE_REVISION}/core/transcriber.cpp"
            ) as member:
                original = member.read().decode()
        patched = build.patch_transcriber_constructor(original)
        # Only insert a handler around the original body; never rewrite its
        # decoding, options, loading, spelling, or context-biasing statements.
        start = patched.index("  try {\n", patched.index("Transcriber::Transcriber("))
        end = patched.index("\n  } catch (...) {", start)
        tail = patched.index(
            "\n}\n\nstd::vector<std::string> Transcriber::keyterms_from_context(", end
        )
        self.assertEqual(
            patched[:start] + patched[start + len("  try {\n") : end] + patched[tail:],
            original,
        )
        compiler = shutil.which(os.environ.get("CXX", "c++"))
        if compiler is None:
            self.skipTest("A host C++20 compiler is required for syntax validation")
        with tempfile.TemporaryDirectory(dir=self.scratch) as directory:
            source = Path(directory) / "transcriber.cpp"
            source.write_text(patched)
            includes = [
                core,
                core / "moonshine-utils",
                core / "ort-utils",
                core / "bin-tokenizer",
                core / "third-party/onnxruntime/include",
                core / "third-party/utf-8",
                core / "third-party",
                core / "third-party/kissfft",
            ]
            result = subprocess.run(
                [
                    compiler,
                    "-std=c++20",
                    "-fsyntax-only",
                    str(source),
                    *[f"-I{path}" for path in includes],
                ],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
