"""Generate all immutable Latin dictionaries without filtering source vocabulary.

The source-data feature is an offline tool, disabled in ordinary Android builds.
The existing AOSP readers remain the semantic source of entries, codePointTable
mapping, flags, whitelist expansions and bigrams; this compiler only packs them.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import struct
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "ime-engine/data/latin-dictionaries"
LANGUAGES = {
    "he": ("he-IL", "extra_he.dict"),
    "ar": ("ar-SA", "extra_ar.dict"),
    "hi": ("hi-IN", "extra_hi.dict"),
    "en": ("en", "main_en.dict"),
    "de": ("de", "main_de.dict"),
    "es": ("es", "main_es.dict"),
    "fr": ("fr", "main_fr.dict"),
    "it": ("it", "main_it.dict"),
    "pt": ("pt-BR", "main_pt_br.dict"),
    "ru": ("ru", "main_ru.dict"),
    "cs": ("cs", "extra_cs.dict"),
    "da": ("da", "extra_da.dict"),
    "el": ("el", "extra_el.dict"),
    "fi": ("fi", "extra_fi.dict"),
    "hr": ("hr", "extra_hr.dict"),
    "lt": ("lt", "extra_lt.dict"),
    "lv": ("lv", "extra_lv.dict"),
    "nb": ("nb", "extra_nb.dict"),
    "nl": ("nl", "extra_nl.dict"),
    "pl": ("pl", "extra_pl.dict"),
    "pt-PT": ("pt-PT", "extra_pt_pt.dict"),
    "ro": ("ro", "extra_ro.dict"),
    "sl": ("sl", "extra_sl.dict"),
    "sr": ("sr", "extra_sr.dict"),
    "sv": ("sv", "extra_sv.dict"),
    "tr": ("tr", "extra_tr.dict"),
}
SECTIONS = [
    "utf8_pool",
    "word_records",
    "folded_words_fst",
    "grouped_ids",
    "contractions_fst",
    "gesture_prefix_fst",
    "gesture_terminals_fst",
    "gesture_initials_fst",
    "common_safe",
    "common_all",
    "shortcut_fst",
    "shortcut_data",
    "bigram_fst",
    "bigram_data",
]


def digest(path: Path) -> dict:
    data = path.read_bytes()
    return {
        "path": str(path.relative_to(ROOT)),
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def source_header(raw: bytes) -> dict:
    if raw.startswith(b"FUMOLX02"):
        return {
            "format": "FUMOLX02",
            "declared_entries": int.from_bytes(raw[8:12], "big"),
        }
    magic, version, options, end = struct.unpack_from(">IHHI", raw)
    assert magic == 0x9BC13AFE and version >= 202
    position = 12

    def string() -> str:
        nonlocal position
        chars = []
        while True:
            first = raw[position]
            position += 1
            if first == 0x1F:
                return "".join(chars)
            if first < 0x20:
                scalar = (first << 16) | int.from_bytes(
                    raw[position : position + 2], "big"
                )
                position += 2
            else:
                scalar = first
            chars.append(chr(scalar))

    fields = []
    while position < end:
        fields.append([string(), string()])
    assert position == end
    tables = [value for key, value in fields if key == "codePointTable"]
    return {
        "format": "AOSP v202+",
        "magic": hex(magic),
        "version": version,
        "options": options,
        "body_offset": end,
        "fields": fields,
        "code_point_table_scalars": len(tables[-1]) if tables else 0,
    }


def inspect_packed(path: Path, stats: dict) -> dict:
    data = path.read_bytes()
    assert data[:8] == b"FUMOLT01"
    entries, max_extra = struct.unpack_from("<II", data, 8)
    assert entries == stats["entries"] and max_extra == stats["max_extra"]
    sections = {}
    slices = {}
    for index, name in enumerate(SECTIONS):
        offset, length = struct.unpack_from("<QQ", data, 16 + index * 16)
        assert offset >= 240 and offset + length <= len(data)
        value = data[offset : offset + length]
        slices[name] = value
        sections[name] = {
            "offset": offset,
            "bytes": length,
            "sha256": hashlib.sha256(value).hexdigest(),
        }
    records = slices["word_records"]
    assert len(records) == entries * 13
    offensive = sum(bool(records[i + 12] & 1) for i in range(0, len(records), 13))
    not_word = sum(bool(records[i + 12] & 2) for i in range(0, len(records), 13))
    assert offensive == stats["offensive"] and not_word == stats["not_word"]
    frequencies = {}
    for at in range(0, len(records), 13):
        frequency = records[at + 11]
        frequencies[str(frequency)] = frequencies.get(str(frequency), 0) + 1
    link_counts = {}
    for name, stride in [("shortcut_data", 7), ("bigram_data", 5)]:
        value = slices[name]
        position = 0
        rows = 0
        links = 0
        while position < len(value):
            count = struct.unpack_from("<I", value, position)[0]
            position += 4 + count * stride
            rows += 1
            links += count
        assert position == len(value)
        link_counts[name] = {"source_entries": rows, "links": links}
    assert link_counts["shortcut_data"]["links"] == stats["shortcuts"]
    assert link_counts["bigram_data"]["links"] == stats["bigrams"] + stats["trigrams"]
    return digest(path) | {
        "entry_count": entries,
        "max_extra": max_extra,
        "source_metrics": stats,
        "frequency_histogram": frequencies,
        "link_counts": link_counts,
        "sections": sections,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--locales", nargs="+", choices=LANGUAGES, default=list(LANGUAGES)
    )
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument(
        "--executable",
        type=Path,
        default=ROOT / "ime-engine/target/release/examples/compile_latin_dictionaries",
    )
    args = parser.parse_args()
    OUTPUT.mkdir(parents=True, exist_ok=True)
    if not args.no_build:
        subprocess.run(
            [
                "cargo",
                "build",
                "--manifest-path",
                str(ROOT / "ime-engine/Cargo.toml"),
                "--offline",
                "--release",
                "-p",
                "ime-latin",
                "--features",
                "source-data",
                "--example",
                "compile_latin_dictionaries",
            ],
            cwd=ROOT,
            check=True,
        )
    base_path = ROOT / "ime-engine/data/latin/sources.json"
    extra_path = ROOT / "ime-engine/data/latin/extra-sources.json"
    base = json.loads(base_path.read_text())
    extra = json.loads(extra_path.read_text())
    supplement = ROOT / "ime-engine/data/latin/supplement-en-sources.json"
    native_path = ROOT / "ime-engine/data/latin/native-sources.json"
    native = json.loads(native_path.read_text())
    extras = {
        Path(item["output"]).name: item
        for item in extra["dictionaries"] + native["dictionaries"]
    }
    receipt_path = OUTPUT / "sources.json"
    previous = (
        json.loads(receipt_path.read_text()).get("dictionaries", {})
        if receipt_path.exists()
        else {}
    )
    for language in args.locales:
        locale, source_name = LANGUAGES[language]
        source = ROOT / "ime-engine/data/latin" / source_name
        destination = OUTPUT / (language + ".bin")
        result = subprocess.run(
            [str(args.executable), locale, str(destination)],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            check=True,
        )
        print(result.stdout, end="", flush=True)
        line = next(
            line
            for line in result.stdout.splitlines()
            if line.startswith("LATIN_SOURCE\t")
        )
        stats = {
            key: int(value)
            for key, value in (field.split("=", 1) for field in line.split("\t")[2:])
        }
        upstream = (
            extras[source_name]
            if source_name in extras
            else base["bundled"][source_name]
        )
        if language == "en":
            metadata = json.loads(supplement.read_text())
            extra_words = digest(supplement.parent / metadata["output"])
            assert extra_words["sha256"] == metadata["output_sha256"]
            context_path = supplement.parent / "english-context.json"
            context = json.loads(context_path.read_text())
            links = digest(context_path.parent / context["output"])
            if links["sha256"] != context["output_sha256"]:
                raise ValueError(
                    "English continuation counts do not match the corpus receipt"
                )
            upstream = upstream | {
                "context": links,
                "context_provenance": digest(context_path),
                "supplement": extra_words,
                "provenance": digest(supplement),
            }
        source_digest = digest(source)
        expected = upstream.get("output_sha256", upstream.get("sha256"))
        assert source_digest["sha256"] == expected
        if source_name in extras:
            assert stats["entries"] == upstream["word_count"]
            assert stats["offensive"] == upstream["possibly_offensive_count"]
            assert stats["not_word"] == upstream["shortcut_only_count"]
            assert stats["shortcuts"] == upstream["shortcuts"]
        previous[language] = {
            "locale": locale,
            "aliases": ["no"] if language == "nb" else [],
            "raw_source": source_digest,
            "raw_header": source_header(source.read_bytes()),
            "upstream_provenance": upstream,
            "packed": inspect_packed(destination, stats),
        }
        receipt = {
            "format": "FUMOLT01 +u32LE count/max_extra +14(offsetu64LE,lenu64LE) sections; typed13-byte word records and immutable FSTs",
            "license": "Apache-2.0, CC0-1.0 and English-Supplement-NOTICE; see upstream_provenance",
            "notice": digest(ROOT / "ime-engine/licenses/LatinIME-NOTICE"),
            "generation_feature": "ime-latin/source-data; disabled in ordinary Android builds",
            "source_policy": "No new vocabulary/flag/shortcut/bigram filtering. Retains all entries yielded by the existing source readers. Earlier upstream import limits remain recorded in upstream_provenance.",
            "source_receipts": [
                digest(base_path),
                digest(extra_path),
                digest(native_path),
            ],
            "generator_sources": [
                digest(ROOT / name)
                for name in [
                    "utils/compile_latin_dictionaries.py",
                    "ime-engine/crates/ime-latin/src/dictionary.rs",
                    "ime-engine/crates/ime-latin/src/packed.rs",
                    "ime-engine/crates/ime-latin/src/packed_compile.rs",
                    "ime-engine/crates/ime-latin/examples/compile_latin_dictionaries.rs",
                ]
            ],
            "dictionaries": previous,
            "total_packed_bytes": sum(
                item["packed"]["bytes"] for item in previous.values()
            ),
        }
        temporary = receipt_path.with_suffix(".writing")
        temporary.write_text(json.dumps(receipt, indent=2, ensure_ascii=False) + "\n")
        temporary.replace(receipt_path)
    print(
        f"Compiled {len(args.locales)} requested locales; recorded {len(previous)}; total bytes={receipt['total_packed_bytes']}"
    )


if __name__ == "__main__":
    main()
