#!/usr/bin/env python3
"""Export the verified MIT TCN trunk to portable standard ONNX operators.

Native feature extraction and layout/DCT emission remain outside the graph.
No checkpoints are executed: the source loader consumes flat float32 weights.
"""

import argparse
import json
import pathlib
import time
import numpy as np
import torch
import onnx
import onnxruntime as ort
from tcn import load_model, parity

p = argparse.ArgumentParser()
p.add_argument("--source", required=True)
p.add_argument("--weights", required=True)
p.add_argument("--parity", required=True)
p.add_argument("--output", required=True)
a = p.parse_args()
torch.set_num_threads(1)
m = load_model(a.source, a.weights)
proof = parity(m, a.parity)


class Trunk(torch.nn.Module):
    def __init__(self, encoder):
        super().__init__()
        self.encoder = encoder

    def forward(self, features):
        m = self.encoder
        h = m.stem(features).transpose(1, 2)
        for block in m.blocks:
            h = block(h)
        h = m.adapter_bn(m.adapter(h.transpose(1, 2))).transpose(1, 2)
        return m.coeff(h), m.gate(h).squeeze(-1)


trunk = Trunk(m).eval()
torch.manual_seed(17)
xy = torch.rand(1, 2, 64)
with torch.no_grad():
    features = m.features(xy)
    expected = trunk(features)
torch.onnx.export(
    trunk,
    (features,),
    a.output,
    input_names=["features"],
    output_names=["coefficients", "gate_logits"],
    opset_version=17,
    dynamo=False,
    external_data=False,
)
model = onnx.load(a.output)
onnx.checker.check_model(model)
opts = ort.SessionOptions()
opts.intra_op_num_threads = 1
opts.inter_op_num_threads = 1
opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
session = ort.InferenceSession(a.output, opts, providers=["CPUExecutionProvider"])
inputs = {"features": features.numpy()}
actual = session.run(None, inputs)
errors = [
    float(np.max(np.abs(e.detach().numpy() - r))) for e, r in zip(expected, actual)
]
assert max(errors) < 0.0005, errors
for _ in range(20):
    session.run(None, inputs)
times = []
for _ in range(200):
    started = time.perf_counter()
    session.run(None, inputs)
    times.append((time.perf_counter() - started) * 1000)
summary = {
    "onnx_bytes": pathlib.Path(a.output).stat().st_size,
    "opset": 17,
    "operators": sorted({node.op_type for node in model.graph.node}),
    "source_flat_parity": proof,
    "onnx_max_abs_error": errors,
    "x86_single_thread_trunk_ms": {
        "p50": float(np.percentile(times, 50)),
        "p95": float(np.percentile(times, 95)),
    },
    "includes": "TCN trunk only; excludes64point sampling/SGfeatures/DCTemission/CTCbeam",
    "runtime": ort.__version__,
}
pathlib.Path(a.output + ".json").write_text(json.dumps(summary, indent=2))
print(json.dumps(summary, indent=2))
