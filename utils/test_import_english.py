"""Offline checks for the shipped English vocabulary and its provenance."""

from io import BytesIO
import json
import unittest
import zipfile

from import_english import DATA, ENGINE, PACKAGES, SOURCES, forms, sha


class EnglishSupplementTest(unittest.TestCase):
    def test_affixes_and_flags(self):
        with zipfile.ZipFile(BytesIO(), "w") as archive:
            archive.writestr(
                "en.aff",
                """PFX U Y 1
PFX U 0 un .
SFX S Y 2
SFX S y ies [^aeiou]y
SFX S 0 s [^y]
SFX M Y 1
SFX M 0 's .
""",
            )
            archive.writestr("en.dic", "4\ntie/USM\nparty/S!\nday/S\npart/c\n")
            self.assertCountEqual(
                forms(archive),
                [(word, False) for word in ["tie", "untie", "ties", "unties", "day"]]
                + [("party", True), ("parties", True)],
            )

    def test_english_sources_match_what_ships(self):
        receipt = json.loads((DATA / "supplement-en-sources.json").read_text())
        self.assertEqual(
            [(s["url"], s["sha256"]) for s in receipt["sources"]],
            list(SOURCES.values()),
        )
        self.assertEqual(receipt["cspell_packages"], sorted(PACKAGES))
        self.assertEqual(
            sha(ENGINE.parent / receipt["notice"]), receipt["notice_sha256"]
        )
        self.assertEqual(sha(DATA / receipt["output"]), receipt["output_sha256"])
        vocabulary = receipt["project_vocabulary"]
        path = DATA / vocabulary["file"]
        self.assertEqual(sha(path), vocabulary["sha256"])
        entries = (DATA / receipt["output"]).read_bytes()
        self.assertEqual(entries[:8], b"FUMOLX02")
        count = int.from_bytes(entries[8:12], "big")
        self.assertEqual(count, receipt["cumulative_spellings"][path.name])
        offset = 12
        spellings = set()
        for _ in range(count):
            length = int.from_bytes(entries[offset : offset + 2], "big")
            spellings.add(entries[offset + 4 : offset + 4 + length].decode().lower())
            offset += length + 6
        self.assertEqual(len(spellings), count)
        self.assertEqual(offset, len(entries))
        for word in path.read_text().splitlines():
            if word and not word.startswith("#"):
                self.assertIn(word.lower(), spellings)
