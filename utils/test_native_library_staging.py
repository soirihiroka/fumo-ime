"""Compile and exercise the actual Gradle NIO staging helper without Gradle.

Optional local timing: FUMO_NATIVE_STAGING_BENCHMARK=/absolute/path/to/generated/uniffi/debug
The fixture only writes beneath its own ignored temporary build directory.
"""

import hashlib
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from kotlin_fixture import compile_fixture

ROOT = Path(__file__).resolve().parents[1]
GRADLE = ROOT / "android/ime-bridge/build.gradle.kts"
FIXTURE = ROOT / "utils/fixtures/native_library_staging.kt"
IMPORTS = """import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.StandardCopyOption
import java.nio.file.Path
import java.nio.file.attribute.FileTime
import java.nio.file.attribute.BasicFileAttributes
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
"""


class NativeLibraryStagingTest(unittest.TestCase):
    def test_actual_helper_safety_identity_fallback_and_content(self):
        script = GRADLE.read_text()
        start = script.index("private object NativeLibraryStaging {")
        end = script.index("\nval localProperties", start)
        helper = script[start:end]
        self.assertTrue(helper.rstrip().endswith("}"))
        scratch = ROOT / "android/ime-bridge/build/native-staging-tests"
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="run-", dir=scratch) as temporary:
            work = Path(temporary)
            source = work / "StagingAudit.kt"
            # Gradle's generated `java` DSL accessor shadows that package in
            # expressions; compile with the same name collision so qualified
            # java.nio paths cannot silently pass only the standalone fixture.
            source.write_text(
                IMPORTS
                + "\nprivate val java = Any()\n"
                + helper
                + "\n"
                + FIXTURE.read_text()
            )
            classes = work / "classes"
            classpath = compile_fixture(source, classes)
            arguments = [str(work)]
            if benchmark := os.environ.get("FUMO_NATIVE_STAGING_BENCHMARK"):
                arguments.append(str(Path(benchmark).resolve(strict=True)))
            result = subprocess.run(
                [
                    "java",
                    "-cp",
                    classpath,
                    "StagingAuditKt",
                    *arguments,
                ],
                capture_output=True,
                text=True,
                timeout=120,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("FUNCTIONAL PASS", result.stdout)
            print("Native helper SHA256", hashlib.sha256(helper.encode()).hexdigest())
            print(result.stdout, end="")


if __name__ == "__main__":
    unittest.main()
