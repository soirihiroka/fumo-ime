"""Compile offline Chinese character n-grams and record deterministic provenance.

Requires the source dictionaries produced by import_chinese_methods.py. Models
are derived MIT/Apache-compatible counts; no neural weights are involved.
"""

from __future__ import annotations

import hashlib
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "ime-engine/data/chinese-key-models"


def digest(path: Path) -> dict:
    data = path.read_bytes()
    return {
        "path": str(path.relative_to(ROOT)),
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def main() -> None:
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
            "--example",
            "compile_key_models",
            "--",
            str(OUTPUT),
        ],
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        cwd=ROOT,
    )
    records = {}
    for line in result.stdout.splitlines():
        name, samples, size, _elapsed = line.split("\t")
        records[name] = digest(OUTPUT / (name + ".msgpack")) | {
            "weighted_samples": int(samples)
        }
        assert records[name]["bytes"] == int(size)
    inputs = [
        ROOT / "ime-engine/data" / name
        for name in [
            "pinyin.msgpack",
            "bopomofo.msgpack",
            "bopomofo-pinyin.msgpack",
            "cangjie5.msgpack",
            "wubi86.msgpack",
            "stroke5.msgpack",
            "chinese-methods-sources.json",
            "chinese-packed/sources.json",
        ]
    ]
    generators = [
        ROOT / name
        for name in [
            "utils/compile_chinese_key_models.py",
            "ime-engine/crates/ime-pinyin/examples/compile_key_models.rs",
            "ime-engine/crates/ime-pinyin/src/dictionary.rs",
            "ime-engine/crates/ime-pinyin/src/dictionary/packed.rs",
            "ime-engine/crates/ime-pinyin/src/method.rs",
            "ime-engine/crates/ime-prediction/src/lib.rs",
            "ime-engine/crates/ime-key/src/lib.rs",
        ]
    ]
    notice = {
        "format_version": 1,
        "algorithm": "CharNGramModel::train_weighted(order=3) from PinyinEngine::key_training_samples",
        "frequency": "Canonical source-frequency u32 weights, saturating sums; no floating log/exp round-trip",
        "sources": [digest(path) for path in inputs],
        "generator_sources": [digest(path) for path in generators],
        "licenses": {
            "pinyin-hans, pinyin9-hans, shuangpin-hans": "Apache-2.0; ime-engine/licenses/PinyinIME-NOTICE",
            "pinyin-hant, pinyin9-hant, shuangpin-hant, zhuyin, zhuyin9": "MIT; ime-engine/licenses/Chinese-bopomofo-LICENSE",
            "cangjie, quick": "MIT; ime-engine/licenses/Chinese-cangjie-LICENSE",
            "wubi": "Apache-2.0; ime-engine/licenses/Chinese-wubi-LICENSE",
            "stroke": "MIT; ime-engine/licenses/Chinese-stroke-LICENSE",
        },
        "models": records,
    }
    (OUTPUT / "sources.json").write_text(
        json.dumps(notice, indent=2, ensure_ascii=False) + "\n"
    )
    print(result.stdout, end="")
    print(
        f"Total compiled model bytes: {sum(model['bytes'] for model in records.values())}"
    )


if __name__ == "__main__":
    main()
