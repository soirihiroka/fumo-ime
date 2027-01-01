#!/usr/bin/env python3
"""Make target-free real-input ORT fixtures; never used as an accuracy test."""

import argparse
import hashlib
import json
import pathlib
import struct
import torch
from tcn import load_model, preprocess, parity


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ["source", "weights", "parity", "dataset", "indices", "output"]:
        p.add_argument("--" + name, required=True, type=pathlib.Path)
    a = p.parse_args()
    torch.set_num_threads(1)
    model = load_model(a.source, a.weights)
    proof = parity(model, a.parity)
    rows = [json.loads(line) for line in a.dataset.read_text().splitlines()]
    indices = json.loads(a.indices.read_text())["raw_indices"]
    a.output.parent.mkdir(parents=True, exist_ok=True)
    with a.output.open("wb") as out, torch.no_grad():
        out.write(b"FUMOTCN1")
        out.write(struct.pack("<I", len(indices)))
        for index in indices:
            xy, reason = preprocess(rows[index])
            assert reason is None
            features = model.features(torch.from_numpy(xy[None]))
            coefficients, gate = model.trunk(torch.from_numpy(xy[None]))
            for tensor in [features, coefficients, gate]:
                out.write(tensor.numpy().astype("<f4").tobytes())

    def sha(path):
        return hashlib.sha256(path.read_bytes()).hexdigest()

    a.output.with_suffix(".manifest.json").write_text(
        json.dumps(
            {
                "dataset_sha256": sha(a.dataset),
                "weights_sha256": sha(a.weights),
                "indices": indices,
                "flat_parity": proof,
                "fixture_sha256": sha(a.output),
                "schema": "FUMOTCN1:uint32count + percase floatfeatures[1,8,64],coefficients[1,32,64],gate[1,32]",
                "scope": "Only the ORT trunk is tested. Feature extraction, DCT readout and beam search are excluded. Expected outputs are used for parity tests only.",
            },
            indent=2,
        )
        + "\n"
    )


if __name__ == "__main__":
    main()
