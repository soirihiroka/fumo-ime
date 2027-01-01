#!/usr/bin/env python3
"""Build audited prefix-valid encoder buckets, never recognition/text filters.

The original finite feature rows are unchanged. Only synthetic unused rows are
excluded from global activation quantization and attention. All original weights,
scales and zero points are preserved. This is a development build tool, not an
application inference path; hardware and full transcript gates are separate.
"""

import os

os.environ["ORT_DISABLE_TELEMETRY"] = "1"

import argparse
import copy
import hashlib
import json
from pathlib import Path

import numpy as np
import onnx
import onnxruntime as ort
from onnx import TensorProto, helper, numpy_helper
from onnx.external_data_helper import set_external_data
from onnxruntime.tools.ort_format_model.ort_model_processor import (
    OrtFormatModelProcessor,
)

from expand_quantized_ops import expand, options
from prepare_encoder_probe import SOURCE_SHA, sha


def masked_bucket(dynamic_model, bucket):
    if not 4 <= bucket <= 512 or bucket % 4:
        raise ValueError(
            "Audited bucket capacity must be a multiple of four within 4..512"
        )
    model = copy.deepcopy(dynamic_model)
    if [x.name for x in model.graph.input] != ["features"]:
        raise ValueError("Only the pinned original encoder is supported")
    if [x.name for x in model.graph.output] != ["encoded"]:
        raise ValueError("Unexpected original encoder output")
    all_names = {x for n in model.graph.node for x in [*n.input, *n.output]}
    if any(x.startswith("fumo_") for x in all_names):
        raise ValueError("Graph already contains diagnostic mask names")
    for value in [model.graph.input[0], model.graph.output[0]]:
        dimension = value.type.tensor_type.shape.dim[1]
        dimension.ClearField("dim_param")
        dimension.dim_value = bucket
    model.graph.input.append(
        helper.make_tensor_value_info("fumo_valid_frames", TensorProto.INT64, [])
    )
    arrays = {
        "fumo_positions": np.arange(bucket, dtype=np.int64),
        "fumo_row_axes": np.array([0, 2], dtype=np.int64),
        "fumo_key_axes": np.array([0, 1, 2], dtype=np.int64),
        "fumo_zero": np.array(0, dtype=np.float32),
        "fumo_negative_inf": np.array(-np.inf, dtype=np.float32),
    }
    model.graph.initializer.extend(
        numpy_helper.from_array(value, name) for name, value in arrays.items()
    )
    nodes = [
        helper.make_node(
            "Less", ["fumo_positions", "fumo_valid_frames"], ["fumo_valid_1d"]
        ),
        helper.make_node(
            "Unsqueeze", ["fumo_valid_1d", "fumo_row_axes"], ["fumo_valid_rows"]
        ),
        helper.make_node(
            "Unsqueeze", ["fumo_valid_1d", "fumo_key_axes"], ["fumo_valid_keys"]
        ),
    ]
    quantizers = softmaxes = 0
    for original in model.graph.node:
        node = copy.deepcopy(original)
        if node.op_type in ("DynamicQuantizeLinear", "DynamicQuantizeMatMul"):
            name = f"fumo_masked_quant_{quantizers}"
            nodes.append(
                helper.make_node(
                    "Where", ["fumo_valid_rows", node.input[0], "fumo_zero"], [name]
                )
            )
            node.input[0] = name
            quantizers += 1
        if node.op_type == "Softmax":
            axis = next(
                (
                    helper.get_attribute_value(a)
                    for a in node.attribute
                    if a.name == "axis"
                ),
                -1,
            )
            if axis != -1:
                raise ValueError("Unexpected attention reduction axis")
            name = f"fumo_masked_logits_{softmaxes}"
            nodes.append(
                helper.make_node(
                    "Where",
                    ["fumo_valid_keys", node.input[0], "fumo_negative_inf"],
                    [name],
                )
            )
            node.input[0] = name
            softmaxes += 1
        nodes.append(node)
    if (quantizers, softmaxes) != (24, 6):
        raise ValueError("Pinned encoder sequence-operation audit no longer matches")
    del model.graph.node[:]
    model.graph.node.extend(nodes)
    model.graph.name = "audited_prefix_valid_encoder_bucket"
    onnx.checker.check_model(model)
    return model


def tensor_bytes(model):
    return {t.name: numpy_helper.to_array(t).tobytes() for t in model.graph.initializer}


def externalize_original(model, original, locations):
    result = copy.deepcopy(model)
    for tensor in result.graph.initializer:
        if tensor.name not in original:
            continue
        if numpy_helper.to_array(tensor).tobytes() != original[tensor.name]:
            raise ValueError(f"Original initializer changed: {tensor.name}")
        offset, length = locations[tensor.name]
        for field in [
            "float_data",
            "int32_data",
            "string_data",
            "int64_data",
            "double_data",
            "uint64_data",
        ]:
            tensor.ClearField(field)
        tensor.raw_data = original[tensor.name]
        set_external_data(tensor, "encoder-weights.bin", offset=offset, length=length)
        tensor.ClearField("raw_data")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Pinned original encoder.ort")
    parser.add_argument("output", type=Path, help="New ignored build directory")
    parser.add_argument("--buckets", default="64,136,256,512")
    args = parser.parse_args()
    if ort.__version__ != "1.29.0" or sha(args.source) != SOURCE_SHA:
        raise ValueError(
            "Requires official ORT1.29 and the pinned original Tiny encoder"
        )
    buckets = sorted({int(x) for x in args.buckets.split(",")})
    args.output.mkdir(parents=True, exist_ok=False)
    dynamic_path = args.output / "source-dynamic.onnx"
    export_options = options()
    export_options.optimized_model_filepath = str(dynamic_path)
    ort.InferenceSession(
        str(args.source), export_options, providers=["CPUExecutionProvider"]
    )
    dynamic = onnx.load(dynamic_path)
    original = tensor_bytes(dynamic)
    graph = OrtFormatModelProcessor(str(args.source), {}, None)._model.Graph()
    expected = {
        graph.Initializers(i).Name().decode(): bytes(
            graph.Initializers(i).RawDataAsNumpy()
        )
        for i in range(graph.InitializersLength())
    }
    if original != expected:
        raise ValueError("Export changed original initializer bytes")
    locations = {}
    weights_path = args.output / "encoder-weights.bin"
    with weights_path.open("wb") as stream:
        for name, data in sorted(original.items()):
            stream.write(b"\0" * ((-stream.tell()) % 64))
            locations[name] = (stream.tell(), len(data))
            stream.write(data)
    records = []
    for bucket in buckets:
        unfolded = args.output / f"bucket-{bucket}-unfolded.onnx"
        basic_path = args.output / f"bucket-{bucket}-basic.onnx"
        onnx.save(masked_bucket(dynamic, bucket), unfolded)
        basic_options = options()
        basic_options.graph_optimization_level = (
            ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
        )
        basic_options.optimized_model_filepath = str(basic_path)
        ort.InferenceSession(
            str(unfolded), basic_options, providers=["CPUExecutionProvider"]
        )
        basic = onnx.load(basic_path)
        if any(
            d.dim_param
            for v in [*basic.graph.input, *basic.graph.output, *basic.graph.value_info]
            for d in v.type.tensor_type.shape.dim
        ):
            raise ValueError("Bucket has unresolved shape metadata")
        expanded, counts = expand(basic)
        shared = externalize_original(expanded, original, locations)
        target = args.output / f"encoder-b{bucket}.onnx"
        onnx.save(shared, target)
        # Loading every external tensor verifies offsets and actual values.
        loaded = tensor_bytes(onnx.load(target))
        for name in loaded.keys() & original.keys():
            if loaded[name] != original[name]:
                raise ValueError(f"External payload changed: {name}")
        ort.InferenceSession(str(target), options(), providers=["CPUExecutionProvider"])
        records.append(
            {
                "bucket": bucket,
                "model": target.name,
                "sha256": sha(target),
                "bytes": target.stat().st_size,
                "expanded_counts": counts,
            }
        )
    manifest = {
        "source_sha256": SOURCE_SHA,
        "runtime": ort.__version__,
        "source_sdk_revision": "d8d8fa29d05ca67441a7719e70099f9f48917a93",
        "source_url": "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/encoder.ort",
        "builder_sha256": sha(Path(__file__)),
        "expansion_builder_sha256": sha(
            Path(__file__).with_name("expand_quantized_ops.py")
        ),
        "policy": "Smallest available bucket >= actual aligned N; unsupported or unaligned N must use original CPU encoder",
        "validated_input_alignment": 4,
        "source_sdk_input_domain": "Pinned SDK feeds only 1280-sample frontend chunks producing four rows; lookahead 16 and left context 96 preserve N modulo 4",
        "valid_frames_input": "fumo_valid_frames",
        "valid_frames_dtype": "int64",
        "valid_frames_shape": [],
        "caller_requirement": "4 <= actual N <= bucket and N modulo 4=0; otherwise original CPU fallback. Retain original valid feature bytes and consume only valid output prefix",
        "weights": {
            "file": weights_path.name,
            "sha256": sha(weights_path),
            "bytes": weights_path.stat().st_size,
        },
        "original_tensor_values": {
            name: {
                "sha256": hashlib.sha256(data).hexdigest(),
                "offset": locations[name][0],
                "bytes": len(data),
            }
            for name, data in sorted(original.items())
        },
        "models": records,
        "scope": "Same-weight backend representation; not a recognition filter or accuracy/latency claim",
    }
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
