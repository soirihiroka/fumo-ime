"""Offline integrity and usage checks for the pinned, unmodified settings icons."""

from pathlib import Path
import hashlib
import json
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
VENDOR = ROOT / "android/app/src/main/java/com/composables/icons/materialsymbols"


class SettingsIconSourcesTest(unittest.TestCase):
    def test_sources_and_shipped_licenses_match_pinned_receipt(self):
        receipt = json.loads((VENDOR / "sources.json").read_text())
        self.assertEqual(receipt["version"], "2.2.1")
        self.assertEqual(
            {str(path.relative_to(VENDOR)) for path in VENDOR.rglob("*.kt")},
            {entry["file"] for entry in receipt["files"]},
        )
        for entry in receipt["files"]:
            with self.subTest(file=entry["file"]):
                data = (VENDOR / entry["file"]).read_bytes()
                self.assertEqual(len(data), entry["bytes"])
                self.assertEqual(hashlib.sha256(data).hexdigest(), entry["sha256"])
        for entry in receipt["licenses"]:
            with self.subTest(license=entry["license"]):
                self.assertEqual(
                    hashlib.sha256((ROOT / entry["file"]).read_bytes()).hexdigest(),
                    entry["sha256"],
                )

    def test_exact_original_icon_set_is_still_used_without_a_full_icon_dependency(self):
        receipt = json.loads((VENDOR / "sources.json").read_text())
        used = set()
        for path in (ROOT / "android/app/src").rglob("*.kt"):
            if path.is_relative_to(VENDOR):
                continue
            source = path.read_text()
            used.update(
                re.findall(r"MaterialSymbols\.Rounded\.([A-Za-z_0-9]+)", source)
            )
            self.assertNotRegex(
                source, r"MaterialSymbols\.(?:RoundedFilled|Outlined)\."
            )
        self.assertEqual(used, set(receipt["used_icons"]))
        self.assertEqual(len(used), 14)
        self.assertNotRegex(
            (ROOT / "android/app/build.gradle.kts").read_text(),
            r"implementation\(libs\.material\.symbols\.",
        )


if __name__ == "__main__":
    unittest.main()
