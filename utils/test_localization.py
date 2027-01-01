"""Validate shipped UI catalogs without Gradle, a device, or network access."""

from collections import Counter
from pathlib import Path
import re
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
LOCALES = {
    "cs",
    "da",
    "de",
    "el",
    "es",
    "fi",
    "fr",
    "hr",
    "it",
    "ja",
    "ko",
    "lt",
    "lv",
    "nb",
    "nl",
    "pl",
    "pt",
    "pt-rBR",
    "ro",
    "ru",
    "sl",
    "sr",
    "sv",
    "tr",
    "b+zh+Hans",
    "b+zh+Hant",
}
PLACEHOLDERS = re.compile(r"%(\d+)\$([sdf])")


def entries(path):
    root = ET.parse(path).getroot()
    names = [node.attrib["name"] for node in root]
    if len(names) != len(set(names)):
        raise AssertionError(f"Duplicate resources in {path}")
    return {node.attrib["name"]: node for node in root}


class LocalizationTest(unittest.TestCase):
    def test_every_supported_language_has_complete_catalogs_and_valid_formats(self):
        for module in ("app", "ime-bridge"):
            resources = ROOT / "android" / module / "src/main/res"
            default = entries(resources / "values/ui_strings.xml")
            actual = {
                p.parent.name.removeprefix("values-")
                for p in resources.glob("values-*/ui_strings.xml")
            }
            self.assertEqual(LOCALES, actual, module)
            for locale in sorted(LOCALES):
                path = resources / f"values-{locale}/ui_strings.xml"
                translated = entries(path)
                self.assertLessEqual(default.keys(), translated.keys(), str(path))
                for name, original in default.items():
                    with self.subTest(module=module, locale=locale, name=name):
                        node = translated[name]
                        self.assertEqual(original.tag, node.tag)
                        variants = list(node) if node.tag == "plurals" else [node]
                        expected = (
                            original.find("item[@quantity='other']")
                            if original.tag == "plurals"
                            else original
                        )
                        if node.tag == "plurals":
                            self.assertEqual(
                                {"zero", "one", "two", "few", "many", "other"},
                                {item.attrib["quantity"] for item in node},
                            )
                        for item in variants:
                            self.assertTrue(item.text and item.text.strip())
                            self.assertEqual(
                                Counter(PLACEHOLDERS.findall(expected.text or "")),
                                Counter(PLACEHOLDERS.findall(item.text or "")),
                            )
                            self.assertNotRegex(item.text, r"FUMO\d|XQZ\d|⟪\d+⟫|\[\[")

    def test_all_native_lookup_keys_have_android_resources(self):
        bridge = ROOT / "android/ime-bridge/src/main"
        source = (
            bridge
            / "kotlin/org/furrysoftwarefoundation/fumokeyboard/bridge/NativeStrings.kt"
        ).read_text()
        keys = {
            key.replace(r"\$", "$")
            for key in re.findall(r'^    "((?:[^"\\]|\\.)*)" to', source, re.MULTILINE)
        }
        native = ROOT / "ime-engine/crates/ime-render/src"
        for path in (native / "android/draw").glob("*.rs"):
            for key in re.findall(
                r's\.(?:text|format_text)\("([^"\n]+)"', path.read_text()
            ):
                self.assertIn(key, keys, str(path))

    def test_app_language_picker_declares_the_shipped_locales(self):
        config = ET.parse(
            ROOT / "android/app/src/main/res/xml/locales_config.xml"
        ).getroot()
        tags = {
            node.attrib["{http://schemas.android.com/apk/res/android}name"]
            for node in config
        }
        self.assertEqual(
            {"en", "zh-Hans", "zh-Hant", "pt-BR"}
            | {
                locale
                for locale in LOCALES
                if not locale.startswith("b+") and locale != "pt-rBR"
            },
            tags,
        )


if __name__ == "__main__":
    unittest.main()
