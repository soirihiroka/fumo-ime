"""Exercise the exact production filesystem publication core without Gradle."""

import hashlib
import subprocess
import tempfile
import unittest
from pathlib import Path

from kotlin_fixture import compile_fixture

ROOT = Path(__file__).resolve().parents[1]
SOURCE = (
    ROOT
    / "android/app/src/main/java/org/furrysoftwarefoundation/fumokeyboard/speech/QnnEncoderAssets.kt"
)
IMPORTS = """import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.io.RandomAccessFile
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.UUID
"""


class QnnEncoderAssetsTest(unittest.TestCase):
    def test_exact_publication_core(self):
        production = SOURCE.read_text()
        helper = production[
            production.index("internal object EncoderAssetPublication {") :
        ]
        scratch = ROOT / "android/app/build/qnn-encoder-assets-tests"
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="run-", dir=scratch) as temporary:
            work = Path(temporary)
            source = work / "QnnAssetsAudit.kt"
            source.write_text(
                IMPORTS
                + helper
                + "\n"
                + (ROOT / "utils/fixtures/qnn_encoder_assets.kt").read_text()
            )
            classes = work / "classes"
            classpath = compile_fixture(source, classes)
            result = subprocess.run(
                [
                    "java",
                    "-cp",
                    classpath,
                    "QnnAssetsAuditKt",
                    str(work),
                ],
                capture_output=True,
                text=True,
                timeout=120,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("FUNCTIONAL PASS", result.stdout)
            print(
                "Publication helper SHA256", hashlib.sha256(helper.encode()).hexdigest()
            )
            print(result.stdout, end="")


if __name__ == "__main__":
    unittest.main()
