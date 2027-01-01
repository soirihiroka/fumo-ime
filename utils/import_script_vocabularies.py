"""Build Arabic/Hindi word-frequency dictionaries from pinned CC0 HPLT shards.

Build dependency: pyarrow==26.0.1 (Apache-2.0). Downloaded corpora stay in
ignored models/. Only shipped dictionary inputs and provenance are versioned.
"""

from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import shutil
import struct
import unicodedata
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
RECEIPT = ROOT / "ime-engine/data/latin/native-sources.json"


def digest(path: Path) -> str:
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def import_corpus(source: dict, cache: Path) -> dict:
    import pyarrow.parquet as pq

    language = source["language"]
    path = cache / (language + ".parquet")
    if not path.is_file() or digest(path) != source["sha256"]:
        cache.mkdir(parents=True, exist_ok=True)
        temporary = path.with_suffix(".partial")
        with (
            urllib.request.urlopen(source["url"], timeout=60) as response,
            temporary.open("wb") as output,
        ):
            shutil.copyfileobj(response, output, 1024 * 1024)
        assert temporary.stat().st_size == source["bytes"]
        assert digest(temporary) == source["sha256"]
        temporary.replace(path)
    frequencies: Counter[str] = Counter()
    separators: dict[int, str] = {}
    classified: set[str] = set()
    documents = 0
    tokens = 0
    for batch in pq.ParquetFile(path).iter_batches(batch_size=512, columns=["text"]):
        for text in batch.column(0).to_pylist():
            text = unicodedata.normalize("NFC", text)
            for character in set(text) - classified:
                if (
                    not unicodedata.category(character).startswith(("L", "M"))
                    and character not in "'’\u200c\u200d"
                ):
                    separators[ord(character)] = " "
                classified.add(character)
            words = [
                word.strip("'’\u200c\u200d")
                for word in text.translate(separators).split()
            ]
            words = [
                word
                for word in words
                if 1 <= len(word) <= 48 and any(c.isalpha() for c in word)
            ]
            frequencies.update(words)
            tokens += len(words)
            documents += 1
    # Same resident-size ceiling as existing AOSP imports. Retain source counts
    # in provenance and use one documented log-count quantizer for both scripts.
    retained = sorted(
        ((word, count) for word, count in frequencies.items() if count >= 2),
        key=lambda item: (-item[1], item[0]),
    )[:225_000]
    maximum = max(count for _, count in retained)
    output = ROOT / "ime-engine/data/latin" / ("extra_" + language + ".dict")
    with output.open("wb") as destination:
        destination.write(b"FUMOLX02" + struct.pack(">I", len(retained)))
        for word, count in retained:
            spelling = word.encode("utf-8")
            weight = max(
                1, min(255, round(255 * math.log1p(count) / math.log1p(maximum)))
            )
            destination.write(
                struct.pack(">HBB", len(spelling), weight, 0) + spelling + b"\0\0"
            )
    result = source | {
        "documents": documents,
        "tokens": tokens,
        "source_word_count": len(frequencies),
        "word_count": len(retained),
        "shortcuts": 0,
        "possibly_offensive_count": 0,
        "shortcut_only_count": 0,
        "offensive_annotations": "Not supplied by this corpus",
        "output": str(output.relative_to(ROOT)),
        "output_sha256": digest(output),
        "output_bytes": output.stat().st_size,
    }
    print(
        language, documents, tokens, len(retained), result["output_bytes"], flush=True
    )
    return result


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--cache", type=Path, default=ROOT / "models/native-script-corpora"
    )
    args = parser.parse_args()
    receipt = json.loads(RECEIPT.read_text())
    receipt["dictionaries"] = [
        import_corpus(source, args.cache) for source in receipt["dictionaries"]
    ]
    RECEIPT.write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n")


if __name__ == "__main__":
    main()
