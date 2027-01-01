"""Convert the pinned AOSP Pinyin source lexicon into portable engine data."""

from __future__ import annotations

import argparse
import math
from pathlib import Path
from tempfile import TemporaryDirectory

import msgpack
from aosp_sources import download


def convert(source: Path, destination: Path) -> int:
    rows: list[tuple[str, str, float, int]] = []
    for number, line in enumerate(source.read_text(encoding="utf-16").splitlines(), 1):
        fields = line.split()
        if len(fields) < 4:
            raise ValueError(f"Invalid dictionary row {number}")
        frequency = float(fields[1])
        if not math.isfinite(frequency) or frequency <= 0:
            raise ValueError(f"Invalid frequency on row {number}")
        spelling = " ".join(fields[3:]).lower()
        rows.append((spelling, fields[0], frequency, int(fields[2])))
    destination.parent.mkdir(parents=True, exist_ok=True)
    with destination.open("wb") as output:
        msgpack.pack(sorted(rows), output, use_bin_type=True)
    return len(rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "source",
        type=Path,
        nargs="?",
        help="Optional local UTF-16 source; otherwise download the pinned file",
    )
    parser.add_argument(
        "destination",
        type=Path,
        nargs="?",
        default=Path(__file__).resolve().parents[1] / "ime-engine/data/pinyin.msgpack",
    )
    args = parser.parse_args()
    with TemporaryDirectory() as temporary:
        source = args.source or download(
            "PinyinIME",
            "jni/data/rawdict_utf16_65105_freq.txt",
            Path(temporary) / "pinyin.txt",
        )
        print(f"Exported {convert(source, args.destination)} source entries")


if __name__ == "__main__":
    main()
