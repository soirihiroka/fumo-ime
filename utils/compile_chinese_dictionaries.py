"""Compile immutable Chinese conversion indexes and record source/license digests.

The compile-dictionaries Cargo feature is an offline generation tool only. Normal
Android builds leave it disabled, so raw MessagePack sources are not embedded.
"""

from __future__ import annotations

import hashlib
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "ime-engine/data/chinese-packed"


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
        for path in OUTPUT.glob("*")
        if path.suffix in {".bin", ".index"}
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
            "compile-dictionaries",
            "--example",
            "compile_dictionaries",
            "--",
            str(OUTPUT),
        ],
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        cwd=ROOT,
    )
    profiles = {}
    shared = None
    for line in result.stdout.splitlines():
        name, records, groups, size = line.split("\t")
        if name == "shared":
            shared = {
                "unique_strings": int(records),
                "unique_entries": int(groups),
                "bytes": int(size),
            }
        else:
            profiles[name] = digest(OUTPUT / (name + ".index")) | {
                "entries": int(records),
                "groups": int(groups),
            }
            assert profiles[name]["bytes"] == int(size)
    paths = sorted(
        path for path in OUTPUT.glob("*") if path.suffix in {".bin", ".index"}
    )
    payloads = [digest(path) for path in paths]
    changed = [
        item["path"]
        for item in payloads
        if before.get(Path(item["path"]).name) != item["sha256"]
    ]
    sources = [
        ROOT / "ime-engine/data" / name
        for name in [
            "pinyin.msgpack",
            "bopomofo.msgpack",
            "bopomofo-pinyin.msgpack",
            "cangjie5.msgpack",
            "wubi86.msgpack",
            "stroke5.msgpack",
            "chinese-methods-sources.json",
        ]
    ]
    generators = [
        ROOT / name
        for name in [
            "utils/compile_chinese_dictionaries.py",
            "ime-engine/crates/ime-pinyin/examples/compile_dictionaries.rs",
            "ime-engine/crates/ime-pinyin/src/dictionary.rs",
            "ime-engine/crates/ime-pinyin/src/dictionary/compile.rs",
            "ime-engine/crates/ime-pinyin/src/dictionary/packed.rs",
            "ime-engine/crates/ime-pinyin/src/method.rs",
        ]
    ]
    receipt = {
        "format": "FUMOCN01: little-endian shared UTF-8 offsets/entry records; per-profile groups, entry IDs, ranked frontiers and fuzzy FST",
        "generation_feature": "ime-pinyin/compile-dictionaries; disabled in product builds",
        "runtime": "borrowed immutable tables; no whole-lexicon deserialization, sorting, frontier or FST construction",
        "shared": shared,
        "sources": [digest(path) for path in sources],
        "generator_sources": [digest(path) for path in generators],
        "profiles": profiles,
        "payloads": payloads,
        "total_bytes": sum(item["bytes"] for item in payloads),
        "licenses": {
            "pinyin-hans, pinyin9-hans, shuangpin-hans": "Apache-2.0; ime-engine/licenses/PinyinIME-NOTICE",
            "pinyin-hant, pinyin9-hant, shuangpin-hant, zhuyin, zhuyin9": "MIT; ime-engine/licenses/Chinese-bopomofo-LICENSE",
            "cangjie, quick": "MIT; ime-engine/licenses/Chinese-cangjie-LICENSE",
            "wubi": "Apache-2.0; ime-engine/licenses/Chinese-wubi-LICENSE",
            "stroke": "MIT; ime-engine/licenses/Chinese-stroke-LICENSE",
        },
    }
    (OUTPUT / "sources.json").write_text(
        json.dumps(receipt, indent=2, ensure_ascii=False) + "\n"
    )
    print(result.stdout, end="")
    print(f"Total packed bytes: {receipt['total_bytes']}")
    print("Changed payloads:", changed)


if __name__ == "__main__":
    main()
