"""Compile immutable multilingual expression/name indexes with license provenance.

Source catalogs remain editable inputs. Normal builds disable compile-expressions
and embed only these immutable tables plus the existing Unicode emoji crate.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "ime-engine/data/expressions-packed"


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
            "ime-emoji",
            "--features",
            "compile-expressions",
            "--example",
            "compile_expressions",
            "--",
            str(OUTPUT),
        ],
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        cwd=ROOT,
    )
    counts = {}
    for line in result.stdout.splitlines():
        name, entries, keys, size = line.split("\t")
        counts[name] = {
            "entries": int(entries),
            "keys_or_utf8_bytes": int(keys),
            "bytes": int(size),
        }
    packages = tomllib.loads((ROOT / "ime-engine/Cargo.lock").read_text())["package"]
    package = next(item for item in packages if item["name"] == "emojis")
    cargo_cache = (
        Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/src"
    )
    emoji_source = next(cargo_cache.glob("*/emojis-" + package["version"]))
    license_id = tomllib.loads((emoji_source / "Cargo.toml").read_text())["package"][
        "license"
    ]
    licenses = ROOT / "ime-engine/licenses"
    for source, target in [
        ("LICENSE-MIT", "Emoji-Engine-MIT.txt"),
        ("LICENSE-UNICODE", "Emoji-Unicode-3.0.txt"),
    ]:
        (licenses / target).write_bytes((emoji_source / source).read_bytes())
    payloads = [
        digest(path)
        for path in sorted(OUTPUT.glob("*"))
        if path.suffix in {".bin", ".index"}
    ]
    sources = [
        ROOT / name
        for name in [
            "ime-engine/data/expressions/emoji.catalog",
            "ime-engine/data/expressions/kaomoji.catalog",
            "ime-engine/data/expressions/README.md",
            "utils/import_expressions.py",
            "utils/import_native_emoji_keywords.py",
            "ime-engine/data/expressions/native-sources.json",
            "ime-engine/licenses/Unicode-CLDR.txt",
            "ime-engine/licenses/Adao-MIT.txt",
            "ime-engine/licenses/Emoji-Engine-MIT.txt",
            "ime-engine/licenses/Emoji-Unicode-3.0.txt",
        ]
    ]
    generators = [
        ROOT / name
        for name in [
            "utils/compile_expression_indexes.py",
            "ime-engine/crates/ime-emoji/examples/compile_expressions.rs",
            "ime-engine/crates/ime-emoji/src/expressions.rs",
            "ime-engine/crates/ime-emoji/src/expressions/compile.rs",
            "ime-engine/crates/ime-emoji/src/expressions/packed.rs",
        ]
    ]
    receipt = {
        "format": "FUMOEX01 aliases/FUMONM01 names; little-endian shared UTF-8 strings, sorted prefix rows and ordered expression/name IDs",
        "generation_feature": "ime-emoji/compile-expressions; disabled in product builds",
        "emoji_dependency": {
            "name": "emojis",
            "version": package["version"],
            "registry_checksum": package["checksum"],
            "license": license_id,
        },
        "catalog_provenance": "Source catalogs; pinned upstreams and additional user-provided face provenance in ime-engine/data/expressions/README.md",
        "license_selection": "MIT plus Unicode-3.0 for emojis; Unicode CLDR and Adao notices retained separately",
        "sources": [digest(path) for path in sources],
        "generator_sources": [digest(path) for path in generators],
        "counts": counts,
        "payloads": payloads,
        "total_bytes": sum(item["bytes"] for item in payloads),
    }
    (OUTPUT / "sources.json").write_text(
        json.dumps(receipt, indent=2, ensure_ascii=False) + "\n"
    )
    print(result.stdout, end="")
    print(f"Total packed bytes: {receipt['total_bytes']}")
    print(
        "Changed payloads:",
        [
            item["path"]
            for item in payloads
            if before.get(Path(item["path"]).name) != item["sha256"]
        ],
    )


if __name__ == "__main__":
    main()
