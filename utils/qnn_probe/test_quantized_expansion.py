#!/usr/bin/env python3
"""Independent CPU semantic fixtures for same-weight diagnostic expansion.

Run with ORT_DISABLE_TELEMETRY=1 and official ORT1.29. Not a QNN quality test.
"""

import itertools
import unittest
import numpy as np
import onnxruntime as ort
from onnx import helper, TensorProto, numpy_helper
from expand_quantized_ops import expand, options

rng = np.random.default_rng(17713)


def run_fixture(kind, b_unsigned, per_channel, zps, bias, batched):
    m, k, n = 3, 16, 7
    a_shape = (2, m, k) if batched else (m, k)
    output_shape = [2, m, n] if batched else [m, n]
    a = (
        rng.uniform(-2, 3, a_shape).astype(np.float32)
        if kind == "DynamicQuantizeMatMul"
        else rng.integers(0, 256, a_shape, dtype=np.uint8)
    )
    # Include exact DQL rounding ties on a representable scale.
    if kind == "DynamicQuantizeMatMul":
        a.flat[:8] = [0, 255, 0.5, 1.5, 2.5, 254.5, 127.5, 128.5]
    b = (
        rng.integers(0, 256, (k, n), dtype=np.uint8)
        if b_unsigned
        else rng.integers(-128, 128, (k, n), dtype=np.int8)
    )
    bs = (
        np.linspace(0.001, 0.023, n, dtype=np.float32)
        if per_channel
        else np.array(0.013, dtype=np.float32)
    )
    bz = (
        (
            rng.integers(95, 145, n, dtype=np.uint8)
            if b_unsigned
            else np.zeros(n, dtype=np.int8)
        )
        if per_channel
        else np.array(127 if b_unsigned else 0, dtype=b.dtype)
    )
    init = [numpy_helper.from_array(b, "B"), numpy_helper.from_array(bs, "B_scale")]
    if zps:
        init.append(numpy_helper.from_array(bz, "B_zero"))
    if bias:
        init.append(
            numpy_helper.from_array(rng.normal(0, 0.2, n).astype(np.float32), "bias")
        )
    if kind == "DynamicQuantizeMatMul":
        inputs = ["A", "B", "B_scale", "B_zero" if zps else "", "bias" if bias else ""]
    else:
        init.append(
            numpy_helper.from_array(np.array(0.017, dtype=np.float32), "A_scale")
        )
        if zps:
            init.append(
                numpy_helper.from_array(np.array(113, dtype=np.uint8), "A_zero")
            )
        inputs = [
            "A",
            "B",
            "A_scale",
            "B_scale",
            "A_zero" if zps else "",
            "B_zero" if zps else "",
            "bias" if bias else "",
        ]
    graph = helper.make_graph(
        [
            helper.make_node(
                kind, inputs, ["Y"], domain="com.microsoft", name="original"
            )
        ],
        "quantized_semantic_fixture",
        [
            helper.make_tensor_value_info(
                "A",
                TensorProto.FLOAT
                if kind == "DynamicQuantizeMatMul"
                else TensorProto.UINT8,
                list(a_shape),
            )
        ],
        [helper.make_tensor_value_info("Y", TensorProto.FLOAT, output_shape)],
        init,
    )
    original = helper.make_model(
        graph,
        opset_imports=[
            helper.make_opsetid("", 20),
            helper.make_opsetid("com.microsoft", 1),
        ],
        ir_version=10,
    )
    transformed, _ = expand(original)
    entry = {
        "kind": kind,
        "B_dtype": str(b.dtype),
        "per_column": per_channel,
        "explicit_zero_points": zps,
        "bias": bias,
        "batched_A": batched,
    }
    try:
        first = ort.InferenceSession(
            original.SerializeToString(), options(), providers=["CPUExecutionProvider"]
        )
        expected = first.run(None, {"A": a})[0]
    except Exception as error:
        entry["original_runtime_error"] = str(error)
        return entry
    try:
        second = ort.InferenceSession(
            transformed.SerializeToString(),
            options(),
            providers=["CPUExecutionProvider"],
        )
        actual = second.run(None, {"A": a})[0]
        difference = np.abs(expected - actual)
        entry.update(
            bit_equal=bool(np.array_equal(expected, actual)),
            max_abs=float(difference.max()),
            rms=float(np.sqrt(np.mean(difference.astype(np.float64) ** 2))),
        )
    except Exception as error:
        entry["expanded_runtime_error"] = str(error)
    return entry


class ExpansionSemantics(unittest.TestCase):
    def test_all_64_optional_quantization_cases(self):
        self.assertEqual(ort.__version__, "1.29.0")
        count = 0
        for kind in ["DynamicQuantizeMatMul", "MatMulIntegerToFloat"]:
            for flags in itertools.product([False, True], repeat=5):
                with self.subTest(kind=kind, flags=flags):
                    result = run_fixture(kind, *flags)
                    self.assertNotIn("original_runtime_error", result)
                    self.assertNotIn("expanded_runtime_error", result)
                    self.assertTrue(result["bit_equal"], result)
                    count += 1
        self.assertEqual(count, 64)


if __name__ == "__main__":
    unittest.main()
