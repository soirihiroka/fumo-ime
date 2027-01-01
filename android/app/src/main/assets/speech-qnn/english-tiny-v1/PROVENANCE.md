# English Tiny QNN encoder representation

Source: original Moonshine English Tiny streaming `encoder.ort`, SHA256
`617e403b2aae48f2474e0b148bf835deb9510bc8692efeabfe27203959a3256e`,
from https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/encoder.ort.
Original SDK reference: `moonshine-ai/moonshine`
`d8d8fa29d05ca67441a7719e70099f9f48917a93`. The full original MIT notice is in
LICENSE.txt. These are required runtime assets; no recordings, evaluation data,
new trained weights or compiled device-specific QNN caches are included.

Reproduce with official Linux ONNX Runtime 1.29.0, numpy, onnx and flatbuffers:

```sh
ORT_DISABLE_TELEMETRY=1 python utils/qnn_probe/build_masked_encoder.py \
  ORIGINAL_ENCODER.ort NEW_IGNORED_OUTPUT_DIRECTORY
```

The generator pins the source checksum, checks all 158 original initializer
values against the ORT FlatBuffer and records their hashes/offsets in
manifest.json. The four ONNX graphs share those original bytes in
encoder-weights.bin. Shape-dependent constants remain in the individual graphs.
Original integer operations are expanded using their official semantics; no
weights, scales, zero points, audio, valid feature rows, tokenizer or recognition
results are changed by this representation.

Only the pinned SDK's aligned input domain is supported: N is positive,
divisible by four, and at most 512. Its transcriber feeds the frontend whole
1280-sample blocks, producing four feature rows each; the 16-frame lookahead and
96-frame left context preserve this alignment. Other lengths must use the
original CPU encoder.

The caller selects the smallest capacity B covering N and supplies scalar int64
fumo_valid_frames=N. Valid input rows stay unchanged. Synthetic unused rows are
excluded before all 24 global activation quantizers and before all 6 attention
Softmax key reductions; the caller consumes only the N valid output rows. Plain
zero padding without these masks is not equivalent.

Only an explicitly selected experimental QNN route may load these files. CPU/AUTO, other
models, frontend, adapter, decoder and tokenizer retain their original paths.
The manifest and every graph/weight checksum must be verified before use.
Hardware precision, graph assignment, cold compilation and full transcription
quality require separate runtime evidence; asset checksums alone make no speed
or accuracy claim.

The released HTP provider uses FP16 and can bypass parts of the original dynamic
integer activation arithmetic. Its calculations and recognized words may differ
from the original CPU route; no equivalent-accuracy guarantee is made. The
original CPU route remains the default, and no text substitution or
word-dependent fallback is part of this representation.
