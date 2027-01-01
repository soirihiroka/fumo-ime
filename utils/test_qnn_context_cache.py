"""Compile/test the production filesystem cache, without ORT/Gradle/devices.

OpenSSL is a host-test-only SHA-256 oracle; production uses the existing Rust
SHA-256 callback and adds no cryptographic or other third-party dependency.
"""

from pathlib import Path
import os
import shlex
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT / "android/ime-bridge/src/main/cpp/moonshine"
FIXTURE = ROOT / "utils/fixtures/qnn_context_cache.cpp"


class QnnContextCacheTest(unittest.TestCase):
    def test_production_cache_filesystem_ownership_and_concurrency(self):
        compiler = shutil.which(os.environ.get("CXX", "c++"))
        if not compiler or not shutil.which("pkg-config"):
            self.skipTest("A host C++17 compiler and pkg-config/OpenSSL are required")
        flags = subprocess.run(
            ["pkg-config", "--cflags", "--libs", "libcrypto"],
            text=True,
            capture_output=True,
            check=True,
        ).stdout
        library_directory = subprocess.run(
            ["pkg-config", "--variable=libdir", "libcrypto"],
            text=True,
            capture_output=True,
            check=True,
        ).stdout.strip()
        scratch = ROOT / "android/build/qnn-context-cache-tests"
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=scratch) as directory:
            work = Path(directory)
            executable = work / "cache-tests"
            engine = ROOT / "ime-engine"
            subprocess.run(
                [
                    "cargo",
                    "build",
                    "--locked",
                    "-p",
                    "ime-qnn-cache",
                    "--example",
                    "cache_abi",
                    "--target-dir",
                    str(engine / "target"),
                ],
                cwd=engine,
                check=True,
            )
            result = subprocess.run(
                [
                    compiler,
                    "-std=c++17",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-O1",
                    "-g",
                    str(FIXTURE),
                    str(engine / "target/debug/examples/libcache_abi.a"),
                    "-lpthread",
                    "-ldl",
                    "-lm",
                    f"-I{NATIVE}",
                    *shlex.split(flags),
                    f"-Wl,-rpath,{library_directory}",
                    "-o",
                    str(executable),
                ],
                capture_output=True,
                text=True,
                timeout=120,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            fixtures = work / "fixtures"
            fixtures.mkdir()
            result = subprocess.run(
                [str(executable), str(fixtures)],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("QNN cache PASS", result.stdout)
            print(result.stdout, end="")


if __name__ == "__main__":
    unittest.main()
