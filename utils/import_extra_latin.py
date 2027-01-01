"""Import pinned Apache-2.0 AOSP weighted vocabularies as compact UTF-8 records.

No corpus is downloaded at runtime. See generated sources.json for byte digests,
word counts, applicable build license declaration and upstream metadata.
"""

from __future__ import annotations
import argparse
import os
import collections
import concurrent.futures
import gzip
import hashlib
import json
import re
import struct
import tempfile
from pathlib import Path
from aosp_sources import download, REVISIONS

ROOT = Path(__file__).resolve().parents[1]
LANGUAGES = "cs da el fi hr lt lv nb nl pl pt_PT ro sl sr sv tr he".split()
REVISION = REVISIONS["LatinIME"]
BASE = f"https://android.googlesource.com/platform/packages/inputmethods/LatinIME/+/{REVISION}/"


def import_one(language: str) -> dict:
    source_language = {"he": "iw"}.get(language, language)
    source = f"dictionaries/{source_language}_wordlist.combined.gz"
    with tempfile.TemporaryDirectory(prefix="fumo-wordlist-") as temporary:
        cached = Path(os.environ.get("FUMO_WORDLIST_CACHE", "/nonexistent")) / (
            language + ".gz"
        )
        raw = (
            cached.read_bytes()
            if cached.is_file()
            else download(
                "LatinIME", source, Path(temporary) / "source.gz"
            ).read_bytes()
        )
    lines = gzip.decompress(raw).decode("utf-8").splitlines()
    entries = []
    flags_seen = collections.Counter()
    for line in lines[1:]:
        if not line.strip():
            continue
        if line.startswith("  shortcut="):
            match = re.fullmatch(r"  shortcut=(.*),f=(whitelist|\d+)", line)
            if not match or not entries:
                raise ValueError(f"{language}: invalid shortcut {line!r}")
            word, frequency = match.groups()
            entries[-1][3].append(
                (word, 15 if frequency == "whitelist" else int(frequency))
            )
            continue
        if not line.startswith(" word="):
            raise ValueError(f"{language}: unsupported combined record {line!r}")
        fields = dict(
            part.split("=", 1)
            for part in re.split(
                r",(?=(?:f|flags|originalFreq|possibly_offensive|not_a_word)=)",
                line.strip(),
            )
        )
        word, frequency, flags = fields["word"], fields["f"], fields.get("flags", "")
        flags_seen.update(filter(None, flags.split(":")))
        flag_bits = (
            1
            if fields.get("possibly_offensive") == "true"
            or "offensive" in flags
            or "blacklist" in flags
            else 0
        ) | (2 if fields.get("not_a_word") == "true" or "not_a_word" in flags else 0)
        entries.append([word, int(frequency), flag_bits, []])
    source_count = len(entries)
    entries = [e for e in entries if e[0] and len(e[0]) <= 48]
    # Romanian's million inflections otherwise produce a disproportionate
    # resident index. A stable frequency cap keeps the highest-weight 225k.
    if len(entries) > 225000:
        entries = sorted(entries, key=lambda e: -e[1])[:225000]
    records = []
    for word, frequency, flags, shortcuts in entries:
        encoded = word.encode("utf-8")
        record = (
            struct.pack(">HBB", len(encoded), frequency, flags)
            + encoded
            + struct.pack(">H", len(shortcuts))
        )
        for shortcut, weight in shortcuts:
            encoded = shortcut.encode("utf-8")
            record += struct.pack(">HB", len(encoded), weight) + encoded
        records.append(record)
    result = b"FUMOLX02" + struct.pack(">I", len(entries)) + b"".join(records)
    target = ROOT / "ime-engine/data/latin" / f"extra_{language.lower()}.dict"
    target.write_bytes(result)
    return {
        "language": language,
        "source_url": BASE + source + "?format=TEXT",
        "source_sha256": hashlib.sha256(raw).hexdigest(),
        "source_bytes": len(raw),
        "source_header": lines[0],
        "source_word_count": source_count,
        "word_count": len(entries),
        "shortcuts": sum(len(e[3]) for e in entries),
        "possibly_offensive_count": sum(bool(e[2] & 1) for e in entries),
        "shortcut_only_count": sum(bool(e[2] & 2) for e in entries),
        "source_flags": dict(flags_seen),
        "output": str(target.relative_to(ROOT)),
        "output_sha256": hashlib.sha256(result).hexdigest(),
        "output_bytes": len(result),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--languages", nargs="+", choices=LANGUAGES, default=LANGUAGES)
    args = parser.parse_args()
    # License is declared as default applicable to the entire package. The
    # dictionary subtree contains no Android.bp or per-file license override.
    audit = ROOT / "ime-engine/data/latin/upstream"
    audit.mkdir(parents=True, exist_ok=True)
    for name in ["Android.bp", "NOTICE"]:
        download("LatinIME", name, audit / name)
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        imported = list(pool.map(import_one, args.languages))
    receipt = {
        "project": "AOSP LatinIME source dictionaries",
        "revision": REVISION,
        "license": "Apache-2.0",
        "license_declaration_url": BASE + "Android.bp",
        "license_declaration": "package.default_applicable_licenses -> packages_inputmethods_LatinIME_license -> SPDX-license-identifier-Apache-2.0; visibility __subpackages__",
        "notice_url": BASE + "NOTICE",
        "notice": "ime-engine/licenses/LatinIME-NOTICE",
        "license_declaration_sha256": hashlib.sha256(
            (audit / "Android.bp").read_bytes()
        ).hexdigest(),
        "notice_sha256": hashlib.sha256((audit / "NOTICE").read_bytes()).hexdigest(),
        "format": "FUMOLX02 + u32 BE count; records u16 BE UTF-8 byte length, u8 original frequency, u8 flags (bit0 offensive, bit1 not-a-word), UTF-8 bytes, u16 shortcut count, each shortcut u16 UTF-8 length + u8 weight + UTF-8",
        "limitations": "These AOSP sources contain unigrams, not contextual bigrams. No invented frequency ranks or network inference. Sources predate modern vocabulary. Each language is capped at its highest-frequency 225000 words for resident memory; actual source and retained counts are recorded.",
        "dictionaries": imported,
    }
    existing_path = ROOT / "ime-engine/data/latin/extra-sources.json"
    if existing_path.exists():
        previous = {
            item["language"]: item
            for item in json.loads(existing_path.read_text())["dictionaries"]
        }
        previous.update({item["language"]: item for item in imported})
        receipt["dictionaries"] = [
            previous[key] for key in LANGUAGES if key in previous
        ]
    (ROOT / "ime-engine/data/latin/extra-sources.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n"
    )
    for item in imported:
        print(
            item["language"],
            item["word_count"],
            item["output_bytes"],
            item["source_flags"],
        )


if __name__ == "__main__":
    main()
