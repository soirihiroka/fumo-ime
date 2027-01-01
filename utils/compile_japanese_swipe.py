"""Pack the unchanged Japanese romaji phonetic vocabulary and gesture indexes."""

from __future__ import annotations
import hashlib
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "ime-engine/data/japanese-lexicon/swipe.bin"


def digest(path):
    raw = path.read_bytes()
    return {
        "path": str(path.relative_to(ROOT)),
        "bytes": len(raw),
        "sha256": hashlib.sha256(raw).hexdigest(),
    }


def main():
    result = subprocess.run(
        [
            "cargo",
            "run",
            "--manifest-path",
            str(ROOT / "ime-engine/Cargo.toml"),
            "--offline",
            "--release",
            "-p",
            "ime-japanese",
            "--features",
            "source-data",
            "--example",
            "compile_japanese_swipe",
            "--",
            str(OUTPUT),
        ],
        cwd=ROOT,
        check=True,
        text=True,
        stdout=subprocess.PIPE,
    )
    summary = next(
        line
        for line in result.stdout.splitlines()
        if line.startswith("weighted_samples=")
    )
    counts = {k: int(v) for field in summary.split() for k, v in [field.split("=", 1)]}
    receipt = {
        "format_version": 1,
        "algorithm": "JapaneseEngine::key_training_samples -> LatinDictionary::from_words -> compile_dictionary; unchanged normalization, word ordering, weights, frequency scaling and gesture IDs",
        "source_feature": "source-data is an offline generator/oracle only; product uses borrowed static tables",
        "license": "Apache-2.0 OpenWnn source vocabulary; ime-engine/licenses/OpenWnn-NOTICE",
        "sources": [
            digest(ROOT / "ime-engine/data/japanese.msgpack"),
            digest(ROOT / "ime-engine/data/japanese-connections.msgpack"),
        ],
        "generator_sources": [
            digest(ROOT / p)
            for p in [
                "utils/compile_japanese_swipe.py",
                "ime-engine/crates/ime-japanese/examples/compile_japanese_swipe.rs",
                "ime-engine/crates/ime-japanese/src/lexicon/source.rs",
                "ime-engine/crates/ime-latin/src/dictionary.rs",
                "ime-engine/crates/ime-latin/src/packed_compile.rs",
                "ime-engine/crates/ime-latin/src/gesture.rs",
                "ime-engine/Cargo.lock",
            ]
        ],
        "output": digest(OUTPUT),
        "counts": counts,
    }
    OUTPUT.with_name("swipe-sources.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n"
    )
    print(result.stdout, end="")


if __name__ == "__main__":
    main()
