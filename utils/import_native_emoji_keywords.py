"""Extend the existing emoji catalog with pinned Unicode CLDR native keywords.

No new build dependencies. Raw annotations are cached under ignored models/;
only the required catalog and source receipt are shipped/versioned.
"""

from pathlib import Path
import hashlib
import json
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "ime-engine/data/expressions"
CACHE = ROOT / "models/emoji-annotations"
VERSION = "48.0.0"


def main():
    path = DATA / "emoji.catalog"
    entries = {}
    for line in path.read_text().splitlines():
        if line and not line.startswith("#"):
            text, mapping = line.split("\t", 1)
            entries[text] = json.loads(mapping)
    CACHE.mkdir(parents=True, exist_ok=True)
    sources = []
    for locale in ["he", "ar", "hi"]:
        url = f"https://raw.githubusercontent.com/unicode-org/cldr-json/{VERSION}/cldr-json/cldr-annotations-full/annotations/{locale}/annotations.json"
        cached = CACHE / (locale + ".json")
        if not cached.exists():
            with urllib.request.urlopen(url, timeout=60) as response:
                cached.write_bytes(response.read())
        raw = cached.read_bytes()
        annotations = json.loads(raw)["annotations"]["annotations"]
        for text, record in annotations.items():
            entry = entries.setdefault(text, {})
            terms = record.get("tts", []) + record.get("default", [])
            entry[locale] = list(dict.fromkeys(terms))
            entry["aliases"] = list(
                dict.fromkeys(
                    entry.get("aliases", []) + [term.lower() for term in terms]
                )
            )
        sources.append(
            {
                "locale": locale,
                "url": url,
                "sha256": hashlib.sha256(raw).hexdigest(),
                "bytes": len(raw),
                "annotations": len(annotations),
            }
        )
    with path.open("w") as output:
        output.write(
            "# expression TAB JSON language-to-keywords dictionary; see README.md\n"
        )
        for text, mapping in entries.items():
            output.write(
                text
                + "\t"
                + json.dumps(mapping, ensure_ascii=False, separators=(",", ":"))
                + "\n"
            )
    receipt = {
        "version": VERSION,
        "license": "Unicode-3.0",
        "notice": "ime-engine/licenses/Unicode-CLDR.txt",
        "sources": sources,
        "policy": "Retain original emoji sequences and CLDR tts/default keywords. Existing languages and user-provided face catalogs are preserved.",
        "output_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
    }
    (DATA / "native-sources.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n"
    )
    print(f"Extended {len(entries)} emoji annotations with Hebrew, Arabic and Hindi")


if __name__ == "__main__":
    main()
