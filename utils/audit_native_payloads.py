"""Inspect ELF exports and exact embedded dictionary payloads without loading a DSO."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def inspect(path: Path, payloads: list[Path]) -> dict:
    binary = path.read_bytes()
    sections = subprocess.check_output(
        ["readelf", "-S", "--wide", str(path)], text=True
    )
    dynamic = subprocess.check_output(
        ["readelf", "--dyn-syms", "--wide", str(path)], text=True
    )
    symbols = subprocess.check_output(
        ["readelf", "--syms", "--wide", str(path)], text=True
    )
    sizes = {}
    for line in sections.splitlines():
        match = re.search(
            r"\[\s*\d+\]\s+(\S+)\s+\S+\s+\S+\s+\S+\s+([0-9a-fA-F]+)", line
        )
        if match and match[1] in {
            ".rodata",
            ".text",
            ".data",
            ".bss",
            ".symtab",
            ".strtab",
        }:
            sizes[match[1]] = int(match[2], 16)
    present = []
    for payload in payloads:
        source = payload.read_bytes()
        offset = binary.find(source)
        if offset >= 0:
            present.append(
                {
                    "path": str(payload.relative_to(ROOT)),
                    "bytes": len(source),
                    "offset": offset,
                }
            )
    return {
        "path": str(path.resolve()),
        "bytes": len(binary),
        "sha256": hashlib.sha256(binary).hexdigest(),
        "mtime_ns": path.stat().st_mtime_ns,
        "section_bytes": sizes,
        "raw_c_exports": [
            line.split()[-1]
            for line in dynamic.splitlines()
            if re.search(r"\bfumo_ime_", line)
        ],
        "shared_engine_exports": [
            line.split()[-1]
            for line in dynamic.splitlines()
            if "sharedinputengine" in line.lower()
        ],
        "local_engine_constructor_retained": bool(re.search(r"ImeEngine3new", symbols)),
        "local_pinyin_query_retained": bool(
            re.search(r"PinyinEngine16query_candidates", symbols)
        ),
        "exact_dictionary_payloads": present,
        "exact_dictionary_bytes": sum(item["bytes"] for item in present),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    target = ROOT / "ime-engine/target/aarch64-linux-android/release"
    parser.add_argument("--renderer", type=Path, default=target / "libime_render.so")
    parser.add_argument("--engine", type=Path, default=target / "libime_bindings.so")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    roots = [ROOT / "ime-engine/data", ROOT / "ime-engine/crates/ime-japanese/data"]
    payloads = sorted(
        path
        for root in roots
        for path in root.rglob("*")
        if path.suffix in {".msgpack", ".dict", ".index", ".bin", ".catalog"}
    )
    report = {
        "method": "readelf and exact complete-payload byte search; no runtime model loading inferred",
        "libraries": [inspect(args.renderer, payloads), inspect(args.engine, payloads)],
    }
    output = json.dumps(report, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(output)
    else:
        print(output, end="")


if __name__ == "__main__":
    main()
