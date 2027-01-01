#!/usr/bin/env python3
"""Exact-shape diagnostic representation of the original Tiny encoder.

Development dependencies: ONNX Runtime 1.29, onnx, numpy, flatbuffers. No new
quantization, padding, cropping, weight fitting or model selection is performed.
Outputs are diagnostic artifacts and must go into an ignored directory.
"""

import os

os.environ["ORT_DISABLE_TELEMETRY"] = "1"
import argparse
import hashlib
import json
from pathlib import Path
import numpy as np
import onnx
import onnxruntime as ort
from onnxruntime.tools.ort_format_model.ort_model_processor import (
    OrtFormatModelProcessor,
)

SOURCE_SHA = "617e403b2aae48f2474e0b148bf835deb9510bc8692efeabfe27203959a3256e"


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--frames", type=int, default=136)
    p.add_argument(
        "--features",
        type=Path,
        help="Original frontend output; must already have exactly the requested shape",
    )
    p.add_argument(
        "--expand-quantized-ops",
        action="store_true",
        help="Expand the existing integer quantization operators without changing initializer bytes",
    )
    a = p.parse_args()
    assert ort.__version__ == "1.29.0", ort.__version__
    assert sha(a.source) == SOURCE_SHA, "Use the pinned original Tiny encoder"
    assert 1 <= a.frames <= 512
    a.output.mkdir(parents=True, exist_ok=True)

    def options(output=None, specialize=False):
        o = ort.SessionOptions()
        o.intra_op_num_threads = 1
        o.inter_op_num_threads = 1
        o.graph_optimization_level = (
            ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
            if specialize
            else ort.GraphOptimizationLevel.ORT_DISABLE_ALL
        )
        if output:
            o.optimized_model_filepath = str(output)
        if specialize:
            o.add_free_dimension_override_by_name("s65", a.frames)
        return o

    dynamic = a.output / "encoder-dynamic.onnx"
    fixed = a.output / "encoder.onnx"
    original = ort.InferenceSession(
        str(a.source), options(dynamic), providers=["CPUExecutionProvider"]
    )
    ort.InferenceSession(
        str(dynamic), options(fixed, True), providers=["CPUExecutionProvider"]
    )
    model = onnx.load(fixed)
    shape = [d.dim_value for d in model.graph.input[0].type.tensor_type.shape.dim]
    assert shape == [1, a.frames, 320], shape
    # Verify actual initializer data, rather than ONNX protobuf serialization.
    graph = OrtFormatModelProcessor(str(a.source), {}, None)._model.Graph()
    initializers = {
        graph.Initializers(i).Name().decode(): bytes(
            graph.Initializers(i).RawDataAsNumpy()
        )
        for i in range(graph.InitializersLength())
    }
    dynamic_values = {
        t.name: onnx.numpy_helper.to_array(t).tobytes()
        for t in onnx.load(dynamic).graph.initializer
    }
    assert dynamic_values == initializers, (
        "Dynamic export changed original weights/constants"
    )
    retained = 0
    for t in model.graph.initializer:
        if t.name in initializers:
            assert onnx.numpy_helper.to_array(t).tobytes() == initializers[t.name], (
                t.name
            )
            retained += 1
    expansion_counts = None
    if a.expand_quantized_ops:
        from expand_quantized_ops import expand

        model, expansion_counts = expand(model)
        onnx.save(model, fixed)
    static = ort.InferenceSession(
        str(fixed), options(), providers=["CPUExecutionProvider"]
    )
    rng = np.random.default_rng(9715)
    comparisons = []
    for scale in (0.0, 1.0, 12.0):
        features = (rng.standard_normal(shape) * scale).astype("<f4")
        if scale == 1.0 and a.features is not None:
            raw = np.fromfile(a.features, dtype="<f4")
            assert raw.size == int(np.prod(shape)), "No padding/cropping is allowed"
            features = raw.reshape(shape)
        expected = original.run(None, {original.get_inputs()[0].name: features})[0]
        actual = static.run(None, {static.get_inputs()[0].name: features})[0]
        assert np.array_equal(expected, actual), (
            "Representation is not CPU-bit-identical"
        )
        comparisons.append(
            {
                "scale": scale,
                "maxAbs": float(np.max(np.abs(expected - actual))),
                "bitEqual": True,
            }
        )
        if scale == 1.0:
            features.tofile(a.output / "features.f32")
            expected.astype("<f4").tofile(a.output / "expected.f32")
    result = {
        "runtime": ort.__version__,
        "sourceSha256": SOURCE_SHA,
        "frames": a.frames,
        "inputName": static.get_inputs()[0].name,
        "outputName": static.get_outputs()[0].name,
        "initializerCount": len(initializers),
        "retainedOriginalInitializers": retained,
        "comparisons": comparisons,
        "files": {
            name: sha(a.output / name)
            for name in ("encoder.onnx", "features.f32", "expected.f32")
        },
        "scope": "Exact N encoder only; not padding, streaming STT or end-to-end acceleration proof",
    }
    if a.features is not None:
        result["frontendFeatureSha256"] = sha(a.features)
    if expansion_counts is not None:
        result["exactExpansionCounts"] = expansion_counts
    (a.output / "manifest.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
