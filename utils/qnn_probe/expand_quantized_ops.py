"""Diagnostic semantic expansion of the existing quantized graph, never re-quantizes.
Primary definitions: ORT v1.29.0 ContribOperators.md and
onnxruntime/contrib_ops/cpu/quantization/dynamic_quantize_matmul.cc.
For the audited model: float32 scalar A scales, scalar/per-column B scales.
"""

from pathlib import Path
import copy
import collections
import hashlib
import json
import onnx
import onnxruntime as ort
from onnx import helper, TensorProto


def tensors(model):
    return {t.name: t for t in model.graph.initializer}


def fingerprint(model):
    return {
        t.name: hashlib.sha256(t.SerializeToString()).hexdigest()
        for t in model.graph.initializer
    }


def expand(model):
    result = copy.deepcopy(model)
    initializers = tensors(model)
    names = {x for n in model.graph.node for x in [*n.input, *n.output]}
    infos = {
        v.name: v
        for v in [*model.graph.input, *model.graph.value_info, *model.graph.output]
    }

    def info_shape(name):
        if name in initializers:
            return list(initializers[name].dims)
        if name in infos:
            return [
                d.dim_value if d.HasField("dim_value") else d.dim_param or None
                for d in infos[name].type.tensor_type.shape.dim
            ]
        return None

    def fresh(base):
        name = "fumo_exact_" + base
        index = 0
        while name in names:
            index += 1
            name = "fumo_exact_" + base + "_" + str(index)
        names.add(name)
        return name

    nodes = []
    added_infos = []
    counts = collections.Counter()

    def add(op, inputs, output, base, **attrs):
        nodes.append(
            helper.make_node(op, inputs, [output], name=fresh(base + "_node"), **attrs)
        )

    for index, node in enumerate(model.graph.node):
        if node.domain != "com.microsoft" or node.op_type not in [
            "DynamicQuantizeMatMul",
            "MatMulIntegerToFloat",
        ]:
            nodes.append(copy.deepcopy(node))
            continue
        assert not node.attribute and len(node.output) == 1
        base = str(index)
        a, b = node.input[:2]
        counts[node.op_type] += 1

        def arg(i):
            return node.input[i] if len(node.input) > i else ""

        if node.op_type == "DynamicQuantizeMatMul":
            bs = arg(2)
            bz = arg(3)
            bias = arg(4)
            qa, asc, az = [
                fresh(base + "_" + x)
                for x in ["quantized_a", "a_scale", "a_zero_point"]
            ]
            nodes.append(
                helper.make_node(
                    "DynamicQuantizeLinear",
                    [a],
                    [qa, asc, az],
                    name=fresh(base + "_dynamic_quantize_node"),
                )
            )
            if info_shape(a) is not None:
                added_infos.append(
                    helper.make_tensor_value_info(qa, TensorProto.UINT8, info_shape(a))
                )
            added_infos.extend(
                [
                    helper.make_tensor_value_info(asc, TensorProto.FLOAT, []),
                    helper.make_tensor_value_info(az, TensorProto.UINT8, []),
                ]
            )
            a = qa
        else:
            asc = arg(2)
            bs = arg(3)
            az = arg(4)
            bz = arg(5)
            bias = arg(6)
            shape = info_shape(asc)
            if shape is not None:
                assert shape in [[], [1]], (
                    "Unsupported non-scalar A scale; must preserve CPU FixupScaleTensor/ScaleOutput semantics",
                    node.name,
                    shape,
                )
        # Existing per-column B scales/ZPs are fed unchanged; numpy broadcasting
        # puts the N-column scale on the last axis of every batch/M dimension.
        if bs in initializers:
            assert initializers[bs].data_type == TensorProto.FLOAT
        bshape = info_shape(b)
        scale_shape = info_shape(bs)
        if bshape and scale_shape:
            assert scale_shape in [[], [1], [bshape[-1]]], (
                node.name,
                scale_shape,
                bshape,
            )
        acc, cast, scale = [
            fresh(base + "_" + x)
            for x in ["integer_accumulator", "float_accumulator", "combined_scale"]
        ]
        scaled = fresh(base + "_scaled_output") if bias else node.output[0]
        add("MatMulInteger", [a, b, az, bz], acc, base + "_integer_matmul")
        add("Cast", [acc], cast, base + "_cast", to=TensorProto.FLOAT)
        add("Mul", [asc, bs], scale, base + "_combine_scales")
        add("Mul", [cast, scale], scaled, base + "_rescale")
        if bias:
            add("Add", [scaled, bias], node.output[0], base + "_bias")
        out_shape = info_shape(node.output[0])
        if out_shape is not None:
            added_infos.extend(
                [
                    helper.make_tensor_value_info(acc, TensorProto.INT32, out_shape),
                    helper.make_tensor_value_info(cast, TensorProto.FLOAT, out_shape),
                ]
            )
    del result.graph.node[:]
    result.graph.node.extend(nodes)
    result.graph.value_info.extend(added_infos)
    assert fingerprint(result) == fingerprint(model), (
        "Original initializer bytes/metadata must remain unchanged"
    )
    if not result.graph.name:
        result.graph.name = "moonshine_encoder_exact_expansion"
    onnx.checker.check_model(result)
    return result, dict(counts)


def options():
    o = ort.SessionOptions()
    o.intra_op_num_threads = 1
    o.inter_op_num_threads = 1
    o.graph_optimization_level = ort.GraphOptimizationLevel.ORT_DISABLE_ALL
    return o


def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.exists():
        raise RuntimeError("Refusing to overwrite an existing model")
    model = onnx.load(args.source)
    expanded, counts = expand(model)
    onnx.save(expanded, args.output)
    print(
        json.dumps(
            {
                "source_sha256": hashlib.sha256(args.source.read_bytes()).hexdigest(),
                "output_sha256": hashlib.sha256(args.output.read_bytes()).hexdigest(),
                "expanded_counts": counts,
                "initializers_byte_identical": True,
            }
        )
    )


if __name__ == "__main__":
    main()
