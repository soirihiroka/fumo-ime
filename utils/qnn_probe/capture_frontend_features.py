#!/usr/bin/env python3
"""Run original Moonshine frontend graphs on public speech, with SDK state rules.

This is a frontend/encoder-window diagnostic, not a VAD/transcript recreation.
No samples/features are padded or resized to force a desired encoder shape.
"""

import os

os.environ["ORT_DISABLE_TELEMETRY"] = "1"
import argparse
import hashlib
import json
from pathlib import Path
import wave
import numpy as np
import onnxruntime as ort


def sha(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("model", type=Path)
    p.add_argument("audio", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--chunk-samples", type=int, default=1600)
    a = p.parse_args()
    assert ort.__version__ == "1.29.0", ort.__version__
    cfg = json.loads((a.model / "streaming_config.json").read_text())
    with wave.open(str(a.audio)) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (16000, 1, 2)
        audio = (
            np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").astype(np.float32)
            / 32768
        )
    options = ort.SessionOptions()
    options.intra_op_num_threads = 1
    options.inter_op_num_threads = 1
    weights = ort.InferenceSession(
        str(a.model / "frontend.weights.ort"),
        options,
        providers=["CPUExecutionProvider"],
    )
    weight_values = dict(
        zip([x.name for x in weights.get_outputs()], weights.run(None, {}))
    )
    frontend = ort.InferenceSession(
        str(a.model / "frontend.model.ort"), options, providers=["CPUExecutionProvider"]
    )
    state = {
        "sample_buffer": np.zeros((1, 79), np.float32),
        "sample_len": np.zeros(1, np.int64),
        "conv1_buffer": np.zeros((1, cfg["d_model_frontend"], 4), np.float32),
        "conv2_buffer": np.zeros((1, cfg["c1"], 4), np.float32),
        "frame_count": np.zeros(1, np.int64),
    }
    accumulated = []
    emitted = 0
    selected = None
    windows = []
    for start in range(0, len(audio), a.chunk_samples):
        chunk = audio[start : start + a.chunk_samples]
        outputs = frontend.run(
            None, {**weight_values, **state, "audio_chunk": chunk[None, :]}
        )
        values = dict(zip([x.name for x in frontend.get_outputs()], outputs))
        for name in state:
            state[name] = values[name + "_out"].copy()
        accumulated.append(values["features"].copy())
        features = np.concatenate(accumulated, axis=1)
        total = features.shape[1]
        stable = max(0, total - cfg["total_lookahead"])
        if stable <= emitted:
            continue
        # Exact original encode() rolling window, not a fixed-shape crop.
        window_start = max(0, emitted - 16 * cfg["depth"])
        current = features[:, window_start:, :].copy()
        record = {
            "audioEndSample": start + len(chunk),
            "emittedBefore": emitted,
            "windowStart": window_start,
            "totalFeatures": total,
            "frames": current.shape[1],
        }
        windows.append(record)
        if selected is None and emitted >= 16 * cfg["depth"]:
            selected = (current, record)
        emitted = stable
    assert selected is not None, "Speech fixture too short for a steady encoder window"
    a.output.mkdir(parents=True, exist_ok=True)
    features, window = selected
    path = a.output / "speech-features.f32"
    features.astype("<f4").tofile(path)
    provenance = {
        "runtime": ort.__version__,
        "chunkSamples": a.chunk_samples,
        "waveSha256": sha(a.audio),
        "selected": window,
        "windows": windows,
        "featureSha256": sha(path),
        "featureMin": float(features.min()),
        "featureMax": float(features.max()),
        "sourceFiles": {
            name: sha(a.model / name)
            for name in (
                "frontend.model.ort",
                "frontend.weights.ort",
                "streaming_config.json",
            )
        },
        "reference": "Moonshine d8d8fa29 core/moonshine-streaming-model.cpp process_audio_chunk(), state reset(), encode()",
        "scope": "Original frontend graph/state rules on real speech; not transcriber VAD segmentation or transcript proof",
    }
    (a.output / "speech-feature-provenance.json").write_text(
        json.dumps(provenance, indent=2) + "\n"
    )
    print(json.dumps({k: v for k, v in provenance.items() if k != "windows"}, indent=2))


if __name__ == "__main__":
    main()
