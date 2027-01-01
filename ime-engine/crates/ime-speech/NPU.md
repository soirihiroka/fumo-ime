# Android accelerator contract

Automatic dictation uses the original optimized Moonshine models through the
shared full ONNX Runtime 1.29.0 CPU backend when those models are installed.
The separately selected **experimental Qualcomm QNN/HTP** backend accelerates
only the original English Tiny encoder. Its frontend, adapter, decoder and
tokenizer remain on the original CPU path. Unsupported models, encoder lengths
above 512, lengths not divisible by four, and accelerator failures use original
ONNX CPU inference. Actual consumed encoder runs determine the reported backend;
provider discovery or compiled-node assignment does not establish acceleration.

The application bundles the official ORT runtime, QNN plugin and Qualcomm runtime
redistributables with their licenses. It does not redistribute a standalone SDK.
See [the pinned native adapter contract](../../../android/ime-bridge/src/main/cpp/moonshine/README.md)
for exact versions, artifact hashes, ownership and redistribution terms.

QNN uses backend-managed HTP FP16 arithmetic with original quantized weights.
The released provider fuses dynamic integer matmuls into floating-point HTP
operations, so recognized words can differ from CPU results. This is an explicit
experimental choice, not a semantic-identity or general accuracy guarantee.
The full ORT CPU upgrade also preserves original model files/preprocessing rather
than promising identical numeric outputs across runtime versions. No text fixes,
word-specific routing, extra input filtering or model training is used.

Fixed masked encoder graphs share original tensor bytes. A private padded buffer
retains every original valid feature byte; row masks exclude padding before all
24 global activation quantizers, and key masks exclude it before all six attention
Softmax operations. Only valid output rows enter the unchanged decoder. The
pinned SDK feeds 1280-sample frontend chunks producing four rows; its lookahead 16
and left context 96 preserve that alignment. Unsupported shapes are never rounded
or forced into a supported length: the original CPU encoder receives them.

Only explicit QNN preparation extracts private DSP skeletons and verifies the
encoder bundle. Lazy sessions belong to one transcriber and are destroyed before
its original sessions/environment. Local EP contexts use a bounded private cache,
hash-checked atomic publication, live leases, and ORT's opaque device compatibility
validation. Both official supported statuses (optimal and prefer-recompilation)
are accepted; unknown/unsupported results are not reused. First-use preparation,
compilation, cached process startup and warm inference are distinct costs.
Ordinary dictation writes no execution profiles. Opt-in physical tests require
`enableQnnSpeechTest=true` and independently check actual HTP events, complete
speech, worker cancellation, fallback and cache reopening.

The **Hexagon** backend uses Burn and NNAPI. Its capability probes only
apply to that backend.

## Sources checked

- [Android NNAPI guide](https://developer.android.com/ndk/guides/neuralnetworks)
- [NDK API reference](https://developer.android.com/ndk/reference/group/neural-networks)
- Installed NDK 30 `android/NeuralNetworks.h` and `NeuralNetworksTypes.h`.
- [Qualcomm device table](https://docs.qualcomm.com/bundle/publicresource/80-63442-10/topics/QNN_general_overview.md)
- [QNN backend libraries](https://docs.qualcomm.com/bundle/publicresource/80-63442-10/topics/backend.md)
- [QNN DSP specialization](https://docs.qualcomm.com/bundle/publicresource/80-63442-10/topics/dsp_backend.md)
- [QNN HTA specialization](https://docs.qualcomm.com/bundle/publicresource/80-63442-10/topics/hta_backend.md)
- [QNN HTP specialization](https://docs.qualcomm.com/bundle/publicresource/80-63442-10/topics/htp_backend.md)
- [QNN capability properties](https://docs.qualcomm.com/bundle/publicresource/80-63442-10/topics/supported_capabilities.md)
- [QNN interface](https://docs.qualcomm.com/bundle/publicresource/topics/80-63442-10/api-rst_file_include_QNN_QnnInterface_h.html)

Qualcomm's table identifies SM7250 as Hexagon V66. QNN's HTA documentation
supports both A8W8 and A16W8 networks. QNN HTP can run floating-point graphs with
FP16 arithmetic on selected newer SoCs; it does not promise native FP32 math.
These are QNN contracts, not a promise that an installed NNAPI driver exposes
those formats. QNN DSP, HTA and HTP are distinct backend libraries.

## Query support before execution

`accelerator_capabilities()` enumerates the NNAPI device name, type, feature
level and driver version. It calls
`ANeuralNetworksModel_getSupportedOperationsForDevices` for typed
FullyConnected and 1x1 Conv2D operations. This only asks the driver for support;
it does not compile or execute the query graphs. The returned records include
the exact queried shape and any query error. A positive response is not proof
of complete model support, successful execution, speed or transcript quality.

The diagnostic shape is 128 rows, 320 input channels and 1280 output channels.
Every actual quantized model graph separately queries its exact operation and
shape before compilation. The available formats are taken from the NDK's
operation definitions rather than guessed from the presence of a tensor enum.
For example, generic NNAPI quant16 tensor types do not make Conv2D support
A16W8. No INT4/INT16 dense support is claimed for this interface.

QNN exposes `propertyHasCapability`, `backendGetSupportedOperations` and
`backendValidateOpConfig` through its versioned interface. Those require a QNN
backend runtime and are not callable through NNAPI. Absence of that runtime is
not evidence of absent silicon support.

The settings probe runs in private `:speech_probe`, outside the keyboard and
recognition process. After the capability queries, one small integer execution
checks correctness on a selected Qualcomm HTA/DSP. The IPC watchdog retires a
stuck probe. NNAPI's timeout hints alone do not guarantee termination.

## Accelerator selection

NNAPI support is specific to an operation and its tensor shape.
The composite `qti-default` and CPU `nnapi-reference` are excluded from NPU
selection. `ANeuralNetworksCompilation_createForDevices` targets one selected
accelerator and disables NNAPI CPU fallback. Float32 CPU fallback for unsuitable
layers happens explicitly in our Rust code and is counted separately.

## Quantization and precision selection

Each model saves its own `Precision`: Automatic, FP32 or INT8. QNN instead uses
backend-managed Automatic precision without overwriting those preferences.
Explicit global FP16 selection remains unavailable; QNN's FP16 encoder does not
turn its original CPU frontend/decoder into FP16.

| Requested backend | Automatic precision | FP32 | INT8 |
| --- | --- | --- | --- |
| Automatic | Optimized ONNX CPU when installed; otherwise existing FP32 route | Vulkan FP32, CPU retry | Optimized ONNX CPU when installed; otherwise Hexagon hybrid |
| ONNX | Original quantized-model CPU | Rejected | Original quantized-model CPU |
| Experimental QNN | Managed FP16 HTP + original CPU | Direct API rejected; app requests Automatic | Original quantized weights, managed arithmetic |
| CPU | CPU FP32 | CPU FP32 | Rejected |
| Vulkan | Vulkan FP32 | Vulkan FP32 | Rejected |
| Hexagon | Hexagon hybrid | Rejected by this implementation | Hexagon hybrid |

For the legacy Hexagon hybrid, INT8 means unsigned 8-bit activations, symmetric signed per-output-channel
8-bit weights and int32 bias for selected encoder MLPs. All other
operations remain float32. It does not mean a smaller downloaded checkpoint.
No FP32 fallback is silently substituted for an explicit INT8 request.

At first use, input-channel ranges are balanced against weight-column ranges:
`x' = x / s`, `w' = w * s`. This preserves the dense operation before rounding.
Divisors are fixed for the session; activation scales may widen. CPU references
validate quantized output after every scale change. Saturation discards the
accelerator output; excessive error disables that layer. Tests cover non-square
matrices, bias, zero channels, extreme divisors, changed inputs, and streaming
whose first calibration sees only a short audio prefix.

No inference speedup is assumed. On-device benchmarks and accuracy checks must
accompany any performance claim.
