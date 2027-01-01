#!/usr/bin/env python3
"""Controlled MIT OpenSwipe pointer-model evaluation on shared real traces.

Requires reviewed, pinned upstream MIT source/checkpoint in an ignored --source
folder. Targets are NEVER passed to the C++ recognizer: only row, aspect, x/y/t.
"""

import argparse
import hashlib
import json
import math
import pathlib
import statistics
import struct
import subprocess
from common import canonical, invalid_reason, metrics

MODEL_SHA = "941272a7017229a73e07d1c0bd766757e739174db3a42fb622c26256b8c46110"
CODE_REV = "da7742dca99b56b589145945be0e8f5c3aa7543c"


def sha(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def prepare(rows, layout, folder):
    spec = json.loads(pathlib.Path(layout).read_text())
    with (folder / "layout.tsv").open("w") as out:
        out.write("letter\tcx\tcy\thalf_w\thalf_h\n")
        for key in spec["keys"]:
            out.write(
                f"{key['letter']}\t{key['cx']:.17g}\t{key['cy']:.17g}\t{key['rx']:.17g}\t{key['ry']:.17g}\n"
            )
    with (folder / "cases.bin").open("wb") as out:
        out.write(b"FUMOSW02")
        out.write(struct.pack("<I", len(rows)))
        for i, row in enumerate(rows):
            points = row.get("data") or []
            out.write(
                struct.pack(
                    "<IfI", i, row["canvas_height"] / row["canvas_width"], len(points)
                )
            )
            geometry = {key["letter"]: key for key in row.get("key_geometry", [])}
            if geometry:
                assert set(geometry) == {key["letter"] for key in spec["keys"]}, (
                    "changing key alphabet requires a matching vocabulary, never implicit remapping"
                )
            out.write(struct.pack("<I", len(spec["keys"]) if geometry else 0))
            for key in spec["keys"] if geometry else []:
                key = geometry[key["letter"]]
                assert (
                    len(key["letter"]) == 1
                    and all(math.isfinite(key[k]) for k in ["cx", "cy", "rx", "ry"])
                    and key["rx"] > 0
                    and key["ry"] > 0
                )
                out.write(
                    struct.pack(
                        "<Iffff",
                        ord(key["letter"]),
                        key["cx"],
                        key["cy"],
                        key["rx"],
                        key["ry"],
                    )
                )
            first = points[0]["t"] if points else 0
            for point in points:
                out.write(
                    struct.pack(
                        "<ffd", point["x"], point["y"], float(point["t"] - first)
                    )
                )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ["source", "weights", "dataset", "layout", "lexicon", "output"]:
        p.add_argument("--" + name, required=True, type=pathlib.Path)
    p.add_argument("--mode", choices=["hybrid", "model-only"], default="hybrid")
    p.add_argument("--compiler", default="g++")
    p.add_argument("--binary", type=pathlib.Path)
    a = p.parse_args()
    assert sha(a.weights) == MODEL_SHA, "unreviewed/different pretrained weights"
    rows = [json.loads(line) for line in a.dataset.read_text().splitlines()]
    folder = a.output.parent
    folder.mkdir(parents=True, exist_ok=True)
    prepare(rows, a.layout, folder)
    cpp = pathlib.Path(__file__).with_suffix(".cpp")
    binary = a.binary or folder / "evaluate"
    sources = [
        a.source / "engine/src" / name
        for name in [
            "swipe_layout.cpp",
            "swipe_net.cpp",
            "swipe_beam.cpp",
            "swipe_geo.cpp",
            "swipe_engine.cpp",
        ]
    ]
    for source in sources:
        assert "SPDX-License-Identifier: MIT" in source.read_text(), (
            "source license not verified"
        )
    if not a.binary:
        subprocess.run(
            [
                a.compiler,
                "-std=c++20",
                "-O3",
                "-DNDEBUG",
                "-I",
                str(a.source / "engine/include"),
                str(cpp),
                *(str(x) for x in sources),
                "-o",
                str(binary),
            ],
            check=True,
        )
    result = folder / f"{a.mode}-results.tsv"
    vocabulary = folder / f"{a.mode}-effective-vocabulary.txt"
    load = folder / f"{a.mode}-load.txt"
    with result.open("w") as out, load.open("w") as err:
        subprocess.run(
            [
                str(binary.resolve()),
                str(a.weights),
                str(a.lexicon),
                str(folder / "layout.tsv"),
                str(folder / "cases.bin"),
                a.mode,
                str(vocabulary),
            ],
            stdout=out,
            stderr=err,
            check=True,
        )
    effective = {canonical(w) for w in vocabulary.read_text().splitlines()}
    results = []
    for line in result.read_text().splitlines():
        fields = line.split("\t")
        i = int(fields[0])
        row = rows[i]
        reason = invalid_reason(row)
        words = fields[2:]
        results.append(
            {
                "index": i,
                "id": row.get("id"),
                "session": row.get("session"),
                "target": canonical(row["word"]),
                "raw_target": row["word"],
                "valid": reason is None,
                "invalid_reason": reason,
                "in_effective_lexicon": canonical(row["word"]) in effective,
                "candidates": words if reason is None else [],
                "unfiltered_candidates": words,
                "decode_us": float(fields[1]),
            }
        )
    assert len(results) == len(rows)
    good = [r for r in results if r["valid"]]
    inside = [r for r in good if r["in_effective_lexicon"]]
    latency = sorted(r["decode_us"] for r in good)
    summary = {
        "engine": "youcoded Conv+BiGRU " + a.mode,
        "source_revision": CODE_REV,
        "model_revision": "c12f9e049ff9fba47c8f489ee807b92c2563a75d",
        "model_sha256": sha(a.weights),
        "dataset_sha256": sha(a.dataset),
        "lexicon_sha256": sha(a.lexicon),
        "layout_sha256": sha(a.layout),
        "source_sha256": {str(x.relative_to(a.source)): sha(x) for x in sources},
        "driver_sha256": sha(cpp),
        "raw_shared_invalid_policy": metrics(results),
        "valid": metrics(good),
        "valid_in_effective_lexicon": metrics(inside),
        "valid_oov": len(good) - len(inside),
        "effective_lexicon_words": len(effective),
        "decode_latency_host_us": {
            "p50": statistics.median(latency),
            "p95": latency[math.ceil(len(latency) * 0.95) - 1],
            "first": results[0]["decode_us"],
        },
        "publisher_default_params": {
            "beam": 48,
            "keys_per_step": 8,
            "frequency_weight": 0.06,
            "geometry_weight": 40 if a.mode == "hybrid" else 0,
        },
        "scoring": "common.py: lowercase NFC + boundary sentence punctuation trim; apostrophes remain; shared invalid rows have empty candidates",
        "latency_scope": "Linux x86 native C++ O3, single thread, inference+beam(+geometry ifhybrid); NOT Android latency",
        "load": load.read_text().strip(),
    }
    a.output.write_text(
        json.dumps({"summary": summary, "cases": results}, indent=2) + "\n"
    )
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
