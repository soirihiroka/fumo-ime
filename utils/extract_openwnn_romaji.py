"""Export the pinned AOSP OpenWnn romaji table as portable MessagePack."""

from __future__ import annotations

import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory

import msgpack
from aosp_sources import download


ENTRY = re.compile(r'put\(("(?:\\.|[^"])*"),\s*("(?:\\.|[^"])*")\)')


def decode_java_string(value: str) -> str:
    return json.loads(value)


def export(source: Path, output: Path) -> int:
    entries: list[tuple[str, str]] = []
    for match in ENTRY.finditer(source.read_text(encoding="utf-8")):
        key = decode_java_string(match.group(1))
        if key:
            entries.append((key, decode_java_string(match.group(2))))
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("wb") as stream:
        msgpack.pack(entries, stream, use_bin_type=True)
    return len(entries)


if __name__ == "__main__":
    repository = Path(__file__).resolve().parents[1]
    with TemporaryDirectory() as temporary:
        source = download(
            "OpenWnn",
            "src/jp/co/omronsoft/openwnn/JAJP/Romkan.java",
            Path(temporary) / "Romkan.java",
        )
        count = export(source, repository / "ime-engine/data/openwnn-romaji.msgpack")
    print(f"exported {count} romaji mappings")
