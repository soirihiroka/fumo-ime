#!/usr/bin/env python3
"""Rewrite unsupported ReduceL2 as standard square/sum/sqrt for minimal ORT.

No weights or scoring change. The matching ORT1.23.2 converter runs separately;
parity against the unmodified graph is required before using the output.
"""

import argparse
import hashlib
import json
import pathlib
import numpy as np
import onnx
from onnx import helper
import onnxruntime as ort


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--input", required=True, type=pathlib.Path)
    p.add_argument("--output", required=True, type=pathlib.Path)
    a = p.parse_args()
    model = onnx.load(a.input)
    nodes = []
    rewritten = 0
    for node in model.graph.node:
        if node.op_type == "Gemm":
            attributes = {
                attr.name: helper.get_attribute_value(attr) for attr in node.attribute
            }
            assert (
                attributes.get("alpha", 1.0) == 1.0
                and attributes.get("beta", 1.0) == 1.0
            )
            inputs = list(node.input[:2])
            name = node.name
            for i, attr in [(0, "transA"), (1, "transB")]:
                if attributes.get(attr, 0):
                    transposed = name + f"/transpose{i}"
                    nodes.append(
                        helper.make_node(
                            "Transpose",
                            [inputs[i]],
                            [transposed],
                            name=transposed,
                            perm=[1, 0],
                        )
                    )
                    inputs[i] = transposed
            product = name + "/product"
            nodes.append(
                helper.make_node(
                    "MatMul",
                    inputs,
                    [product] if len(node.input) > 2 else list(node.output),
                    name=name + "/MatMul",
                )
            )
            if len(node.input) > 2:
                nodes.append(
                    helper.make_node(
                        "Add",
                        [product, node.input[2]],
                        list(node.output),
                        name=name + "/Add",
                    )
                )
            continue
        if node.op_type != "ReduceL2":
            nodes.append(node)
            continue
        attributes = {
            attr.name: helper.get_attribute_value(attr) for attr in node.attribute
        }
        name = node.name or f"l2_{rewritten}"
        square = name + "/square"
        total = name + "/sum"
        axes = name + "/axes"
        model.graph.initializer.append(
            helper.make_tensor(
                axes,
                onnx.TensorProto.INT64,
                [len(attributes.get("axes", []))],
                attributes.get("axes", []),
            )
        )
        nodes.extend(
            [
                helper.make_node(
                    "Mul", [node.input[0], node.input[0]], [square], name=name + "/Mul"
                ),
                helper.make_node(
                    "ReduceSum",
                    [square, axes],
                    [total],
                    name=name + "/ReduceSum",
                    keepdims=attributes.get("keepdims", 1),
                ),
                helper.make_node(
                    "Sqrt", [total], list(node.output), name=name + "/Sqrt"
                ),
            ]
        )
        rewritten += 1
    del model.graph.node[:]
    model.graph.node.extend(nodes)
    onnx.checker.check_model(model)
    a.output.parent.mkdir(parents=True, exist_ok=True)
    onnx.save(model, a.output)
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 1
    opts.inter_op_num_threads = 1
    old = ort.InferenceSession(str(a.input), opts, providers=["CPUExecutionProvider"])
    new = ort.InferenceSession(str(a.output), opts, providers=["CPUExecutionProvider"])
    rng = np.random.default_rng(41876)
    maximum = 0.0
    for _ in range(10):
        features = rng.normal(size=(1, 8, 64)).astype(np.float32)
        before = old.run(None, {"features": features})
        after = new.run(None, {"features": features})
        maximum = max(
            maximum, *(float(np.max(np.abs(x - y))) for x, y in zip(before, after))
        )
    assert maximum < 0.0005, maximum
    receipt = {
        "source_sha256": hashlib.sha256(a.input.read_bytes()).hexdigest(),
        "output_sha256": hashlib.sha256(a.output.read_bytes()).hexdigest(),
        "rewritten_ReduceL2": rewritten,
        "max_abs_error_random10": maximum,
        "runtime": ort.__version__,
    }
    a.output.with_suffix(".provenance.json").write_text(
        json.dumps(receipt, indent=2) + "\n"
    )
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
