#!/usr/bin/env python3
"""Fetch pinned MIT research inputs into an ignored directory, verify, select.

No training weights, GPL runtimes, or custom-licensed FUTO models are fetched.
The public human trace data is MIT; its licence is retained next to the data.
"""

import argparse
import hashlib
import json
import pathlib
import urllib.request

DATA = "https://huggingface.co/datasets/futo-org/swipe.futo.org/resolve/d71bf5fd7f45b3e7c2ed2d76a21b0dbd3b4ba566/"
MODEL = "https://huggingface.co/xxparthparekhxx/compose-keyboard-swipe-encoder/resolve/409f7ae27dc8de8af4ecc8ba9fb12a770b5b1ed6/"
SOURCE = "https://raw.githubusercontent.com/xxparthparekhxx/keyboard/01cc732a04bf2c9c5aba45b12bf40d5efd25adbf/"
FILES = [
    (
        "dataset/test.jsonl",
        DATA + "test.jsonl",
        "d4e42e34ced1cae925a5ec94672bdaf48b4532598a1e39d72884f9c7b588721e",
    ),
    (
        "dataset/LICENSE",
        DATA + "LICENSE",
        "60968505ce2909b45997d104b678eb42474d47174924338cd0fa652abe0fff60",
    ),
    (
        "dataset/qwerty.json",
        DATA + "swipe-5/layouts/qwerty.json",
        "1965ecd59c9e4bff89446bb56ff3a2d0070b16eeae4ce424ce08b06ed6864632",
    ),
    (
        "tcn/swipe_encoder.bin",
        MODEL + "swipe_encoder.bin",
        "d569395f022496a7dd4ae6cb4199306a2ed2f0a0957f9423fd8e249d53b58e9d",
    ),
    (
        "tcn/swipe_words.txt",
        MODEL + "swipe_words.txt",
        "a5341e7cbf4687c8b7761cdc3430b9f4ac21c286dc3746befa46e94f40e7f915",
    ),
    (
        "tcn/swipe_reference.bin",
        SOURCE + "app/src/test/resources/swipe_reference.bin",
        "ec148ab5dbc6cbce98c123748e981a9769e59d7868b7e1f60665fc26d09ccf17",
    ),
]
SOURCES = [
    "LICENSE",
    "ml/MODEL_CARD.md",
    "ml/swipe/__init__.py",
    "ml/swipe/model.py",
    "ml/swipe/beam.py",
    "ml/swipe/layout.py",
    "ml/swipe/train.py",
    "ml/swipe/preprocess.py",
    "ml/tools/export_weights.py",
]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--directory", required=True, type=pathlib.Path)
    p.add_argument("--transfer", action="store_true")
    a = p.parse_args()
    root = a.directory
    root.mkdir(parents=True, exist_ok=True)
    receipts = []
    files = list(FILES)
    if a.transfer:
        files.extend(
            [
                (
                    "dataset/swipe-5/swipe5.jsonl",
                    DATA + "swipe-5/swipe5.jsonl",
                    "08f1a805dbfc4348959f088ef9f829cbcb41f76af33d3235b4932cb65e215555",
                ),
                (
                    "dataset/swipe-5/layouts/spanish.json",
                    DATA + "swipe-5/layouts/spanish.json",
                    "8ae5a1ad12e00d0a7b5d484977f00240fe7a52c2b06ecfbe4432cc8e77cc40a0",
                ),
                (
                    "dataset/swipe-5/layouts/azerty.json",
                    DATA + "swipe-5/layouts/azerty.json",
                    "0d136d1a27aa7fde9df22d6f9ed1751f37eae6382a2cc4b8d689bad7d177c42c",
                ),
                (
                    "dataset/swipe-5/layouts/german.json",
                    DATA + "swipe-5/layouts/german.json",
                    "5a6400efc0d18657511d1873faebf7f669ce54965001d82a25e5dd05a111e063",
                ),
            ]
        )
    for name, url, expected in files + [
        (f"tcn-source/{name}", SOURCE + name, None) for name in SOURCES
    ]:
        target = root / name
        target.parent.mkdir(parents=True, exist_ok=True)
        if not target.exists():
            with (
                urllib.request.urlopen(url, timeout=90) as response,
                target.open("wb") as output,
            ):
                while block := response.read(1024 * 1024):
                    output.write(block)
        digest = hashlib.sha256(target.read_bytes()).hexdigest()
        if expected and digest != expected:
            raise ValueError(f"Checksum mismatch: {target}")
        receipts.append(
            {"file": name, "url": url, "bytes": target.stat().st_size, "sha256": digest}
        )
    lines = (root / "dataset/test.jsonl").read_bytes().splitlines()
    assert len(lines) == 49970
    indices = [round(i * (len(lines) - 1) / 1999) for i in range(2000)]
    selected = [json.loads(lines[i]) for i in indices]
    compacted = 0
    sorted_rows = 0
    raw = root / "dataset/uniform-2000.jsonl"
    raw.write_bytes(b"\n".join(lines[i] for i in indices) + b"\n")
    for index, row in enumerate(selected):
        original = row["data"]
        points = sorted(original, key=lambda p: p["t"])
        sorted_rows += points != original
        row["source_point_count"] = len(points)
        row["source_input_index"] = index
        if len(points) > 257:
            compacted += 1
            collected = []
            for point in points:
                if len(collected) == 256:
                    collected = collected[::2]
                collected.append(point)
            points = collected
        row["data"] = points
    runtime = root / "dataset/uniform-2000-runtime.jsonl"
    runtime.write_text(
        "".join(json.dumps(row, separators=(",", ":")) + "\n" for row in selected)
    )
    manifest = {
        "downloads": receipts,
        "indices": indices,
        "subset_rows": 2000,
        "raw_sha256": hashlib.sha256(raw.read_bytes()).hexdigest(),
        "runtime_sha256": hashlib.sha256(runtime.read_bytes()).hexdigest(),
        "compacted_rows": compacted,
        "timestamp_sorted_rows": sorted_rows,
        "compaction": "Replay all samples; at256retained points keep every second before appending; preserves original first/final endpoints.",
    }
    if a.transfer:
        groups = {tag: [] for tag in ["es", "fr", "de"]}
        layout_tags = {"es": "spanish", "fr": "azerty", "de": "german"}
        with (root / "dataset/swipe-5/swipe5.jsonl").open() as stream:
            for line in stream:
                row = json.loads(line)
                tag = row.get("language")
                if (
                    tag in groups
                    and row.get("dual_finger") == 0
                    and row.get("layout") == layout_tags[tag]
                ):
                    groups[tag].append(row)
        for tag, rows in groups.items():
            indices = [round(i * (len(rows) - 1) / 999) for i in range(1000)]
            selected = [rows[i] for i in indices]
            for index, row in enumerate(selected):
                points = sorted(row["data"], key=lambda p: p["t"])
                row["source_point_count"] = len(points)
                row["source_input_index"] = indices[index]
                if len(points) > 257:
                    collected = []
                    for point in points:
                        if len(collected) == 256:
                            collected = collected[::2]
                        collected.append(point)
                    points = collected
                row["data"] = points
            path = root / f"dataset/swipe-5/{tag}-uniform-1000-runtime.jsonl"
            path.write_text(
                "".join(
                    json.dumps(row, separators=(",", ":")) + "\n" for row in selected
                )
            )
            manifest[f"transfer_{tag}"] = {
                "available_rows": len(rows),
                "subset_rows": len(selected),
                "indices": indices,
                "runtime_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
            }
    (root / "manifest.json").write_text(json.dumps(manifest, indent=2))
    print(
        json.dumps(
            {k: v for k, v in manifest.items() if k not in ["indices", "downloads"]},
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
