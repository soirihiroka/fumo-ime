#!/usr/bin/env python3
"""Prepare target-free native preprocessing/head/beam parity fixtures."""

import argparse
import json
import pathlib
import struct
import numpy as np
import torch
from tcn import load_model, preprocess


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in [
        "source",
        "weights",
        "dataset",
        "layout",
        "indices",
        "results",
        "output",
    ]:
        p.add_argument("--" + name, required=True, type=pathlib.Path)
    a = p.parse_args()
    torch.set_num_threads(1)
    m = load_model(a.source, a.weights)
    rows = [json.loads(s) for s in a.dataset.read_text().splitlines()]
    indices = json.loads(a.indices.read_text())["raw_indices"]
    spec = json.loads(a.layout.read_text())
    expected = json.loads(a.results.read_text())["cases"]
    a.output.parent.mkdir(parents=True, exist_ok=True)
    with a.output.open("wb") as out, torch.no_grad():
        out.write(b"FUMOTCP1")
        out.write(struct.pack("<II", len(indices), len(spec["keys"])))
        for key in spec["keys"]:
            out.write(struct.pack("<I", ord(key["letter"])))
        for index in indices:
            row = dict(rows[index])
            # Android/native points are float32. Quantize BEFORE interpolation
            # on both sides; early-vs-late rounding can flip atan2 at stationary
            # samples and falsely look like a feature implementation mismatch.
            row["data"] = [
                dict(
                    point,
                    x=float(np.float32(point["x"])),
                    y=float(np.float32(point["y"])),
                )
                for point in row["data"]
            ]
            xy, reason = preprocess(row)
            assert reason is None
            points = row["data"]
            out.write(struct.pack("<I", len(points)))
            for point in points:
                out.write(struct.pack("<ffd", point["x"], point["y"], point["t"]))
            by = {k["letter"]: k for k in row.get("key_geometry", spec["keys"])}
            centers = np.array(
                [[by[k["letter"]]["cx"], by[k["letter"]]["cy"]] for k in spec["keys"]],
                np.float32,
            )
            for center in centers:
                out.write(center.astype("<f4").tobytes())
            input = torch.from_numpy(xy[None])
            key_tensor = torch.from_numpy(centers[None])
            coeff, gate = m.trunk(input)
            lp, _ = m(input, key_tensor)
            for tensor in [input, m.features(input), coeff, gate, lp]:
                out.write(tensor.numpy().astype("<f4").tobytes())
            candidates = expected[index]["candidates"]
            out.write(struct.pack("<I", len(candidates)))
            for candidate in candidates:
                text = candidate.encode()
                out.write(struct.pack("<I", len(text)))
                out.write(text)


if __name__ == "__main__":
    main()
