"""Compile exact offline Latin/Japanese character n-grams, with provenance hashes.

The host generators use each real Decoder.key_training_samples implementation;
shipping Start deserializes these counts instead of opening/training vocabularies.
"""

from __future__ import annotations
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "ime-engine/data"


def digest(path: Path) -> dict:
    data = path.read_bytes()
    return {
        "path": str(path.relative_to(ROOT)),
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


def compile_language(language: str) -> dict:
    output = DATA / f"{language}-key-models"
    result = subprocess.run(
        [
            "cargo",
            "run",
            "--manifest-path",
            str(ROOT / "ime-engine/Cargo.toml"),
            "--offline",
            "--release",
            "-p",
            f"ime-{language}",
            *(["--features", "source-data"] if language == "japanese" else []),
            "--example",
            f"compile_{language}_key_models",
            "--",
            str(output),
        ],
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        cwd=ROOT,
    )
    models = {}
    for line in result.stdout.splitlines():
        name, samples, size, _elapsed = line.split("\t")
        models[name] = digest(output / f"{name}.msgpack") | {
            "weighted_samples": int(samples)
        }
        assert models[name]["bytes"] == int(size)
    if language == "latin":
        inputs = sorted((DATA / "latin").glob("*.dict")) + [
            DATA / "latin/extra-sources.json",
            DATA / "latin/native-sources.json",
            DATA / "latin/supplement-en-sources.json",
        ]
        license = "See ime-engine/licenses/English-Supplement-NOTICE, LatinIME-NOTICE and HPLT-CC0-NOTICE; pinned source receipts in data/latin/extra-sources.json and ime-engine/data/latin/sources.json"
        frequency = "Original u8 dictionary frequency, max(1); excludes offensive and shortcut-only words; locale-correct Unicode lowercase (Turkish I→ı and İ→i)"
    else:
        inputs = [DATA / "japanese.msgpack", DATA / "japanese-connections.msgpack"]
        license = "Apache-2.0; ime-engine/licenses/OpenWnn-NOTICE"
        frequency = "Deduplicated source lexical records; max(i32 frequency,1) u32 weight for both original kana reading and existing wana_kana romaji conversion"
    generators = [
        ROOT / "utils/compile_alphabetic_key_models.py",
        ROOT
        / f"ime-engine/crates/ime-{language}/examples/compile_{language}_key_models.rs",
        ROOT / f"ime-engine/crates/ime-{language}/src/engine.rs",
        ROOT / "ime-engine/crates/ime-prediction/src/lib.rs",
        ROOT / "ime-engine/crates/ime-key/src/lib.rs",
        ROOT / "ime-engine/Cargo.lock",
    ]
    generators += [
        ROOT / f"ime-engine/crates/ime-{language}/src" / name
        for name in (["dictionary.rs"] if language == "latin" else ["lexicon.rs"])
    ]
    receipt = {
        "format_version": 1,
        "algorithm": f"CharNGramModel::train_weighted(order=3) from {language} Decoder.key_training_samples; exact integer counts",
        "frequency": frequency,
        "license": license,
        "sources": [digest(p) for p in inputs],
        "generator_sources": [digest(p) for p in generators],
        "models": models,
    }
    (output / "sources.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n"
    )
    print(result.stdout, end="")
    print(f"{language}: {sum(m['bytes'] for m in models.values())} compiled bytes")
    return models


if __name__ == "__main__":
    compile_language("latin")
    compile_language("japanese")
