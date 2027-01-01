# Exact-shape QNN encoder diagnostic

This is a development-only probe, separate from the production STT pipeline.
Use an isolated application ID such as
`org.furrysoftwarefoundation.fumokeyboard.qnnprobe`; the test refuses the normal
keyboard package. Never replace, clear or change the phone's existing keyboard.

`prepare_encoder_probe.py` requires ONNX Runtime 1.29.0, onnx, numpy and
flatbuffers. Give it the original English Tiny `encoder.ort` and an **ignored**
output directory. It verifies the original model SHA, preserves every original
initializer in the dynamic ONNX representation, specializes exactly N frames,
and checks CPU output equality before writing diagnostic fixtures. It does not
pad/crop, retrain, fit weights, change quantization, or patch recognition results.

```sh
ORT_DISABLE_TELEMETRY=1 python prepare_encoder_probe.py ORIGINAL_ENCODER.ort IGNORED_OUTPUT --frames 136
```

`--features CAPTURED.f32 --expand-quantized-ops` uses an already captured exact
window and the reviewed integer-operator expansion. The helper retains all
initializer bytes and checks original-versus-expanded CPU output equality on
that window and fixed diagnostic inputs. This does not imply HTP equality:
provider fusions and HTP precision can change the computed values. Keep the
actual output tensors and test them through the unchanged speech decoder.

The original model is the MIT Moonshine Tiny streaming encoder at
`https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/encoder.ort`,
SHA256 `617e403b2aae48f2474e0b148bf835deb9510bc8692efeabfe27203959a3256e`.
See `ime-engine/licenses/Moonshine-Streaming-LICENSE` and the pinned application
model catalog. No model binaries belong in this source directory.

Include `android/` only in the isolated probe's AndroidTest Kotlin sources, using
an ignored Gradle init script. AGP 9 uses `sourceSets.androidTest.kotlin`, not
`java`, for this external Kotlin directory. That init script must also add
`androidTestImplementation("net.java.dev.jna:jna:5.19.1@aar")`; ordinary app source
and dependencies remain unchanged. The test's C API29 slot offsets were checked
with `offsetof(OrtApi, field)/sizeof(void*)` against the official ORT 1.29.0 AAR
header (the AAR hash is pinned in `../build_moonshine.py`).

Stage `encoder.onnx`, `features.f32`, `expected.f32` and `manifest.json` under the
isolated probe's `cache/onnx-encoder-exact-136/`. Keep its original verified
`encoder.ort` under the normal private Tiny-model directory. Transfer with
`adb -s SERIAL shell -T run-as PROBE_PACKAGE dd of=RELATIVE_PATH`, wait for remote
completion, and verify remote SHA256 before running the instrumentation test.
Install **only the isolated test APK** when updating this harness.

The test first compares original ORT and exact-shape ONNX CPU outputs on the
phone. It then requires real QNN-assigned nodes and actual QNN execution-profile
events. It records encoder-only timings and numerical error in a private cache
report directory. This proves neither end-to-end STT acceleration nor transcript
accuracy: original streaming windows vary, and padding changes the model's math.
Node counts also do not indicate compute share. Keep timing reports, profile
JSON, converted models and output tensors in ignored research/build folders.

After installing the isolated probe and its test APK, `run_encoder_probe.py`
performs synchronous, hash-checked fixture transfers and pulls the actual output
tensors/profiles. It refuses an existing output directory, records device and
original IME/package state, and verifies that state remains unchanged. Coordinate
exclusive device access before invoking it:

```sh
python utils/qnn_probe/run_encoder_probe.py --serial SERIAL \
  --fixture IGNORED_FIXTURE --output android/build/reports/qnn-probe/UNIQUE_RUN
```

Diagnostic `--fp16 0|1` and `--cpu-ops DynamicQuantizeLinear` map to the released
provider's `enable_htp_fp16_precision` and `op_affinity` options. Neither changes
the fixed `libQnnHtp.so` backend or relaxes actual execution checks. A zero FP16
flag does **not** establish FP32 execution: consult the pinned QNN provider/QAIRT
version's documented precision behavior. Pinning a node to CPU can also prevent
its entire fusion from running on HTP. Validate actual node profiles and outputs
rather than assuming either setting improves accuracy or speed.

The optional masked-bucket fixture adds `validFrames` and
`validFramesInputName: "fumo_valid_frames"` to the manifest. Its additional
`original-features.f32` contains the exact unpadded N-frame input; `features.f32`
contains its unchanged prefix and explicit zero tail up to B frames. The
reviewed graph masks every global activation quantizer and attention key before
using that tail. Preserve the original graph's sequence-operation audit and CPU
equivalence tests before considering another model. The probe checks finite CPU
valid-prefix outputs, records bit equality/max absolute/RMS/relative error, and
requires maximum absolute error at most `1e-5` for N-versus-B CPU comparisons.
This accommodates measured FP32 reduction-order differences across widths;
exact-N format conversion/operator expansion continues to require bit equality.

For buckets, `qnn-full-output.f32` preserves all B rows, while
`qnn-output.f32` contains only the valid N rows for decoder replay. The probe also
changes the scalar mask to N-4 and restores N on the **same** live HTP session,
checking CPU equivalence and exact restoration of the first HTP output. This
separate cache check does not substitute the synthetic shorter window into a
speech transcript. Preparation, bindings/environment initialization, CPU model
loading, QNN session compilation, and encoder inference have separate timings;
none alone establishes Android end-to-end transcription latency.

## Original SDK transcript capture and replay (Linux diagnostic)

The [Rust diagnostic](encoder-replay/src/lib.rs) intercepts only the original encoder's
`features[1,N,320] -> encoded[1,N,320]` `OrtApi::Run`. All other calls, model
weights, preprocessing, adapter, decoder and tokenizer remain the original
Moonshine Voice 0.1.6 SDK. It explicitly loads a pinned full ORT library and
copies its official API29 table; it does not depend on `RTLD_NEXT` lookup of a
Python-local shared library. Build from the repository root with Cargo and
libclang. Set `ORT_INCLUDE` to the directory containing the official 1.29
`onnxruntime_c_api.h` and companion headers. Bindgen generates the matching
table in Cargo's build directory. This tool is separate from the Android build.

```sh
export ORT_INCLUDE=/path/to/official/ort/include
export FUMO_DIAG_ORT=/path/to/libonnxruntime.so.1.29.0
manifest=utils/qnn_probe/encoder-replay/Cargo.toml
cargo test --locked --manifest-path "$manifest" -- --include-ignored
cargo build --locked --release --manifest-path "$manifest"
shim="$PWD/utils/qnn_probe/encoder-replay/target/release/libencoder_replay.so"
```

Launch `capture_sdk_encoder.py` with `LD_PRELOAD="$shim"`,
`FUMO_DIAG_ORT` to the explicit full ORT1.29 library, and
`ORT_DISABLE_TELEMETRY=1` **before process initialization**. Supply `--sdk-root`
with the extracted original wheel (including its private DT_NEEDED runtime),
`--models` with all eight original English Tiny files, `--wav` with unchanged
mono PCM16/16kHz audio, and a new ignored `--output` directory. The original
Python SDK's minimal dependencies must be available, although the runner invokes
the original C stream functions directly to avoid the wrapper's implicit polls.

Default direct mode appends the first eight seconds, then the existing Fumo
320-sample silence flush tail, stops, and force-polls. `--schedule streaming`
appends 16000 samples/poll by default; `--chunk-samples 1600` models nominal
100ms append/poll cadence. These deterministic schedules do not reproduce
wall-clock microphone/worker concurrency. No encoder-frame padding is performed.
Every manifest records all model/audio/library hashes, options, schedule, actual
encoder shapes, input/output tensor hashes and every raw transcript snapshot.

For replay, add `--capture BASELINE_DIR --replay-dir TENSOR_DIR`. Tensors must
be named `window_00000.output.f32`, etc. Each current encoder input must match
the corresponding captured input **byte for byte** before substitution. Missing
replacement files explicitly run the original CPU encoder and are reported;
check every window's mode before claiming full coverage. Keep the actual phone
output/profile/assignment receipts and verify their SHAs against replay tensors.
Replay recorded CPU outputs first: the transcript text and segment times should
match baseline, while random line IDs and instrumented latency need not match.

`compare_sdk_replay.py BASELINE_MANIFEST REPLAY_MANIFEST` checks window identity
and tensor hashes, reports exact raw UTF-8 line equality, and calculates
**baseline-relative disagreement**, not ground-truth WER/CER. One matching short
fixture is insufficient to claim general accuracy. Instrumented Linux replay
cannot establish end-to-end phone latency.

`expand_quantized_ops.py SOURCE OUTPUT` is the reviewed same-initializer
representation change used only by these diagnostics. It expands original
`DynamicQuantizeMatMul` / `MatMulIntegerToFloat` into DQL (where needed),
MatMulInteger, float cast, scale multiplication and optional bias. Scalar A
scales and scalar/per-column B scales are supported; unsupported shapes are
rejected. It never rewrites original initializer protobufs. Semantics follow
[ORT1.29's official operator definitions](https://github.com/microsoft/onnxruntime/blob/v1.29.0/docs/ContribOperators.md)
and [CPU implementation](https://github.com/microsoft/onnxruntime/blob/v1.29.0/onnxruntime/contrib_ops/cpu/quantization/dynamic_quantize_matmul.cc).
Run `test_quantized_expansion.py` with official ORT1.29 to independently check
64 combinations of signed/unsigned weights, scalar/per-column scales, optional
zero points, bias, and batched input. CPU equivalence does not imply QNN
equivalence: the released provider's fusion can use pre-DQL float activations
and float-dequantized weights, changing quantized math. Actual tensor and
transcript verification is required before any application integration.

`build_masked_encoder.py ORIGINAL_ENCODER.ort NEW_IGNORED_DIRECTORY` reproduces
the prefix-valid bucket graphs with one shared original-weight file. The source
encoder SHA and ORT1.29 version are mandatory. It folds only static shape
calculations, then uses the same reviewed integer-operator expansion. Original
tensor bytes are checked against the ORT FlatBuffer and their SHA/offsets are
recorded. Shape-specific attention constants stay in each ONNX graph; all
original tensor data lives in the relative `encoder-weights.bin`. The caller
loads `encoder-b64.onnx`, `encoder-b136.onnx`, `encoder-b256.onnx` or
`encoder-b512.onnx` by filesystem path, with that shared file beside them.

This construction preserves valid input features, unlike plain zero padding:
unused activation rows are selected to zero **before every global quantizer**,
and unused attention-key logits are selected to negative infinity before each
Softmax. It preserves the original attention window and all original weights,
scales and zero points. The supported pinned-SDK domain is `4 <= N <= B` and
`N % 4 == 0`; other shapes must use the original CPU encoder. This follows the
original transcriber's 1280-sample frontend blocks producing four rows each,
16-frame lookahead and 96-frame left context. An odd-length ARM CPU comparison
exceeded the equivalence bound and remains an explicit unsupported case, rather
than being hidden by a relaxed tolerance. The caller passes actual N as
scalar int64 `fumo_valid_frames`, retains the exact N feature rows, and consumes
only the N valid output rows. Unsupported sizes use the original encoder.
CPU/ARM reduction-order roundoff, QNN numerical precision, graph assignments,
cold compilation, cache reuse and full transcripts require separate evidence;
the build manifest alone establishes none of those performance/quality claims.
