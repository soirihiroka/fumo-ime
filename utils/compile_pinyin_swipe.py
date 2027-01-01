"""Compile the existing Simplified/Traditional Pinyin phonetic swipe corpora.

Uses the unchanged LatinDictionary::from_words filtering, normalized frequencies,
legacy gesture node IDs and packed compiler. Native glide arrangements are not
expanded; other direct-engine schemes keep their existing dynamic fallback.
"""

from __future__ import annotations

import hashlib
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "ime-engine/data/pinyin-swipe"


def digest(path: Path) -> dict:
    data = path.read_bytes()
    return {
        "path": str(path.relative_to(ROOT)),
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def main() -> None:
    before = {
        path.name: hashlib.sha256(path.read_bytes()).hexdigest()
        for path in OUTPUT.glob("*.bin")
    }
    result = subprocess.run(
        [
            "cargo",
            "run",
            "--manifest-path",
            str(ROOT / "ime-engine/Cargo.toml"),
            "--offline",
            "--release",
            "-p",
            "ime-pinyin",
            "--features",
            "compile-swipe",
            "--example",
            "compile_phonetic_swipe",
            "--",
            str(OUTPUT),
        ],
        cwd=ROOT,
        check=True,
        text=True,
        stdout=subprocess.PIPE,
    )
    profiles = {}
    stats = {}
    for line in result.stdout.splitlines():
        fields = line.split("\t")
        if fields[0] == "LATIN_SOURCE":
            stats = {
                key: int(value)
                for key, value in (field.split("=", 1) for field in fields[2:])
            }
        elif fields[0] == "PINYIN_SWIPE":
            _, name, locale, inputs, entries, size = fields
            output = digest(OUTPUT / (name + ".bin"))
            assert output["bytes"] == int(size)
            assert stats["entries"] == int(entries)
            profiles[name] = output | {
                "locale": locale,
                "input_code_groups": int(inputs),
                "from_words_entries": int(entries),
                "inherited_from_words_exclusions": int(inputs) - int(entries),
                "source_metrics": stats.copy(),
            }
    assert set(profiles) == {"hans", "hant"}
    sources = [
        ROOT / path
        for path in [
            "ime-engine/data/chinese-packed/sources.json",
            "ime-engine/data/chinese-methods-sources.json",
            "ime-engine/data/pinyin.msgpack",
            "ime-engine/data/bopomofo.msgpack",
            "ime-engine/data/bopomofo-pinyin.msgpack",
            "ime-engine/licenses/PinyinIME-NOTICE",
            "ime-engine/licenses/Chinese-bopomofo-LICENSE",
        ]
    ]
    generators = [
        ROOT / path
        for path in [
            "utils/compile_pinyin_swipe.py",
            "ime-engine/crates/ime-pinyin/examples/compile_phonetic_swipe.rs",
            "ime-engine/crates/ime-pinyin/src/swipe_model.rs",
            "ime-engine/crates/ime-pinyin/src/dictionary.rs",
            "ime-engine/crates/ime-latin/src/packed_compile.rs",
            "ime-engine/crates/ime-latin/src/dictionary.rs",
            "ime-engine/crates/ime-latin/src/gesture.rs",
            "ime-engine/crates/ime-latin/src/spelling.rs",
        ]
    ]
    receipt = {
        "format": "FUMOLT01, identical to bundled Latin packed dictionary format",
        "algorithm": "PinyinEngine::key_training_samples -> LatinDictionary::from_words -> ime_latin::compile_dictionary",
        "source_policy": "Exact existing ASCII/apostrophe 2..48-byte from_words filtering and f32 logarithmic frequency normalization; no new pruning or approximation",
        "generation_feature": "ime-pinyin/compile-swipe enables ime-latin/source-data only for the offline compiler",
        "runtime": "Trusted borrowed static tables; two-profile cache; no from_words/trie/index construction on first native Pinyin glide",
        "sources": [digest(path) for path in sources],
        "generator_sources": [digest(path) for path in generators],
        "licenses": {
            "hans": "Apache-2.0, PinyinIME-NOTICE",
            "hant": "MIT, Chinese-bopomofo-LICENSE",
            "compiler": "Existing MIT/Apache-compatible runtime/compiler crates",
        },
        "profiles": profiles,
        "total_bytes": sum(profile["bytes"] for profile in profiles.values()),
    }
    (OUTPUT / "sources.json").write_text(
        json.dumps(receipt, indent=2, ensure_ascii=False) + "\n"
    )
    print(result.stdout, end="")
    print(f"Total packed bytes: {receipt['total_bytes']}")
    print(
        "Changed payloads:",
        [
            profile["path"]
            for profile in profiles.values()
            if before.get(Path(profile["path"]).name) != profile["sha256"]
        ],
    )


if __name__ == "__main__":
    main()
