"""Compile the pinned OpenWnn lexicon into borrowed native tables and FSTs.

Raw MessagePack remains offline source data. The Android build uses only the
packed lexicon; source-data is an explicit generator/integrity-audit feature.
"""

from __future__ import annotations
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "ime-engine/data"
OUTPUT = DATA / "japanese-lexicon/lexicon.bin"


def digest(path: Path) -> dict:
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
            "compile_japanese_lexicon",
            "--",
            str(DATA),
            str(OUTPUT),
        ],
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        cwd=ROOT,
    )
    metadata = {
        key: int(value)
        for field in result.stdout.strip().split()
        for key, value in [field.split("=")]
    }
    notice = {
        "format_version": 1,
        "source_project": "AOSP OpenWnn",
        "source_revision": "5067ec8ec5a80ab12218c961f9b083fbccc71b93",
        "license": "Apache-2.0; ime-engine/licenses/OpenWnn-NOTICE",
        "format": "FUMOJP01, u32 LE word count/frontier limit,12 offset+length u64 LE section descriptors:UTF8pool,32byteword records,kanaFST+groups+IDs,romajiFST+groups+IDs,prefixFST+groups+IDs,sortedu32POSconnections",
        "semantics": "First source (reading,text,leftPOS,rightPOS) record wins; exact frequency ordering and stable prediction ties preserved. Prefix frontiers retain64 unique texts; larger public limits use full index. Every source word and connection remains available.",
        "runtime": "Borrows static strings/records/FST data; no whole-vocabulary MessagePack decode, allocation, romanization, sorting or index construction on first lookup. Only returned candidate word strings are owned.",
        "product_sources": "Default Android build excludes raw source assets; source-data feature is for offline generators/audits only.",
        "sources": [
            digest(DATA / "japanese.msgpack"),
            digest(DATA / "japanese-connections.msgpack"),
        ],
        "generator_sources": [
            digest(ROOT / path)
            for path in [
                "utils/compile_japanese_lexicon.py",
                "ime-engine/crates/ime-japanese/examples/compile_japanese_lexicon.rs",
                "ime-engine/crates/ime-japanese/src/lexicon.rs",
                "ime-engine/crates/ime-japanese/src/lexicon/source.rs",
                "ime-engine/crates/ime-japanese/src/lexicon/packed.rs",
                "ime-engine/Cargo.lock",
            ]
        ],
        "output": digest(OUTPUT),
        "records": metadata,
    }
    OUTPUT.with_name("sources.json").write_text(
        json.dumps(notice, ensure_ascii=False, indent=2) + "\n"
    )
    print(result.stdout, end="")


if __name__ == "__main__":
    main()
