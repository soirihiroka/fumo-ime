# Native streaming speech recognition

Moonshine Voice streaming uses ONNX Runtime for installed optimized models
and Burn 0.21 for the floating-point models. Rust manages model loading,
inference and tokenization. Android supplies 16 kHz mono PCM and manages
the microphone and editor.

The catalog pins official floating-point Safetensors checkpoints by commit and
SHA-256. English offers Tiny, Small and Medium; Japanese offers Tiny and Small;
Chinese (Mandarin) offers Tiny. Selection is saved separately for each language.
Android shows the full MIT license and requires acceptance before downloading.
The Android build supports arm64-v8a and x86_64.
These streaming models are MIT licensed; see `../../licenses/Moonshine-Streaming-LICENSE`.
The non-streaming Community-licensed models are not included.

`Backend::Vulkan` uses Burn's native Vulkan backend (Adreno on Snapdragon).
Inference retains float32 precision: genuine float16 exceeded encoder parity
tolerances on Medium and Japanese checkpoints. CPU fallback uses Rust SIMD
kernels and multithreaded matrix multiplication.
`Backend::Auto` probes real compute and can fall back to the Rust CPU backend.
`Backend::Hexagon` is an explicit experimental hybrid: per-channel int8 encoder
feed-forward matrices run on Qualcomm HTA/DSP through Rust NNAPI bindings.
Attention, audio embedding, convolutions and the decoder remain float32 Burn CPU.
The backend selects a verified `qti-hta` or `qti-dsp` device explicitly; composite
drivers and NNAPI CPU fallback are excluded. This uses the phone's existing
vendor driver, with no ONNX Runtime or downloaded proprietary SDK. Android has
deprecated NNAPI, so availability depends on the installed vendor driver.
Automatic precision does not select Hexagon. Selecting INT8 with the Automatic
backend prefers an installed optimized ONNX model and otherwise uses Hexagon.
Forced-Vulkan transcription and streaming have passed on Adreno 740;
this does not establish support for every Android GPU/driver.

A stream accepts audio concurrently with polling. Each update contains the full
replacement transcript, committed utterances, revisable provisional text, a
revision number, and whether recording has finished. Silence or the bounded
utterance duration commits text. Encoder memory retains stable frames, with the
attention boundary recomputed as more audio arrives. Decoder self-attention and
cross-attention keys/values are cached within each decoding pass. Earlier
hypotheses are decoded against new audio and may change. Preceding editor text and committed utterances supply runtime context hints.
The Rust context extractor ranks uncommon words using the model tokenizer, and
a token trie biases their continuations without forcing them into the output.
Context remains local and is capped at 4,096 characters and 200 terms.

## Development validation

Reference tooling is development-only. It needs Python with PyTorch,
Transformers 5.17 and NumPy; the application needs none of those packages.

```sh
python utils/moonshine_reference.py CHECKPOINT speech.wav REFERENCE
MOONSHINE_CHECKPOINT=CHECKPOINT MOONSHINE_REFERENCE=REFERENCE \
  cargo test --release --manifest-path ime-engine/Cargo.toml -p ime-speech \
  reference_ -- --ignored --nocapture --test-threads=1
cargo run --release --manifest-path ime-engine/Cargo.toml -p ime-speech \
  --example transcribe -- CACHE speech.wav tiny cpu
```

The WAV must contain mono signed 16-bit PCM at 16 kHz. Other CLI model names are
`small`, `medium`, `tiny-ja`, `small-ja` and `tiny-zh`; backends are `cpu`, `vulkan`
and `auto` (`hexagon` requires Android). The CLI downloads missing pinned files before recognition.

Upstream architecture and license references:
- https://github.com/moonshine-ai/moonshine (inspected commit `234f60faa0eb388b01cdf7e60aca232af37aefda`)
- https://moonshine-voice.readthedocs.io/en/latest/models/available-models/
- https://github.com/moonshine-ai/moonshine/blob/main/LICENSE

Reference checks compare encoder activations (maximum absolute error below 0.01,
RMS below 0.001), exact generated token IDs, progressive chunks with unaligned
sample boundaries, final flushing, and cache reuse across utterances. English
checkpoint window metadata is translated to the inclusive attention bounds used
by the current Moonshine Voice encoder; newer CJK checkpoints already encode
those bounds correctly.

Japanese and Mandarin checks use real speech from Google FLEURS at dataset
revision `70bb2e84b976b7e960aa89f1c648e09c59f894dd`:
`ja_jp/audio/test.tar.gz`, member `test/10203675650837159328.wav`, and
`cmn_hans_cn/audio/test.tar.gz`, member `test/10040380210557600780.wav`.
Archives are available under
`https://huggingface.co/datasets/google/fleurs/resolve/REVISION/data/`.
Convert their floating-point WAV samples to signed 16-bit PCM before using the
reference utility. Model parity does not imply error-free transcription.

## Android GPU diagnostics

The settings screen shows adapter/driver identity when the Vulkan compute probe
passes. Failures retain the stage and underlying error; numerical probe failures
include expected and actual values. The probe checks float32 upload/readback,
addition and matrix multiplication. Passing it alone is not full model validation.
The Adreno 740 failure was traced to Cubek 0.2 selecting a matrix kernel with
45,056 bytes of shared memory on a device limited to 32 KiB. The vendored Cubek
patch budgets staged inputs and writer scratch, reduces planes/partitions to fit,
and rejects oversized blueprints. See `../../vendor/cubek-matmul/FUMO-PATCH.md`.
The engine checks deferred GPU errors after readback using `Backend::sync`.
The patched APK passes English Tiny transcription and streaming/editor revisions
on the physical Adreno 740. Japanese Small and Mandarin Tiny GPU transcripts
match their CPU references exactly. The test requires Vulkan and forbids fallback.

To require GPU execution in the Android transcription/streaming test, provide the
reference WAV at the app's `cache/speech-reference.wav`, then run:

```sh
adb -s YOUR_ADB_SERIAL shell am instrument -w -r \
  -e speechBackend vulkan \
  -e class org.furrysoftwarefoundation.fumokeyboard.SpeechTranscriptionTest \
  org.furrysoftwarefoundation.fumokeyboard.test/androidx.test.runner.AndroidJUnitRunner
adb -s YOUR_ADB_SERIAL logcat -d -s FumoSpeechGpu:I FumoSpeechTest:I '*:S'
```

This test uses explicit Vulkan, asserts the actual backend, and cannot pass by
falling back to CPU. `SpeechGpuLanguageTest` additionally compares Japanese Small
and Mandarin Tiny against CPU, requiring those installed models and the 16 kHz
fixtures at `cache/speech-reference-ja.wav` and `cache/speech-reference-zh.wav`.
Run both test classes together to exercise model transitions.

Model downloads run concurrently with per-model cache locks, progress and cancel
controls. Android uses a foreground data-sync service with one progress
notification per transfer. Notification permission is requested when downloading;
declining it does not prevent downloads, but Android suppresses drawer notifications.
Closing settings keeps transfers running. Process death does not automatically
restart transfers; retrying preserves completed verified files.


## Experimental Hexagon path and worker recovery

The downloaded official weights remain unchanged. Encoder MLP weights are
quantized per output channel in Rust at first use. Activations calibrate from
local float32 results, with headroom; overflow or output saturation recomputes
on CPU. Every scale change requires a fresh CPU accuracy check. Layers exceeding
5% relative RMS error are disabled for the session. This local numerical guard
is not a guarantee of transcript accuracy. Calibration and driver compilation
are currently repeated when the worker restarts; this path is not claimed to be
faster than CPU.

Graphs use a fixed 128-row shape and zero-pad tails. The session cache has a
128-graph limit and a 256 MiB estimated allocation budget; vendor-private memory
cannot be precisely accounted for. `hexagon_stats()` distinguishes executed
operations from accepted results, CPU fallbacks, calibration and compilation.
Settings runs its Hexagon compute probe in a separate disposable process with a
20-second watchdog.

Android recognition runs in a private bound `:speech` worker. Cancellation,
timeouts and editor transitions retire that process, allowing a fresh recording
even when a synchronous native call cannot be interrupted. While finalizing,
the microphone button cancels transcription. Worker recovery tests cover a
permanently blocked poll, timeouts, cancellation during binding, native errors,
and successful streaming followed by restart.

To test quantized execution on a device with installed models and fixtures:

```sh
adb -s YOUR_ADB_SERIAL shell am instrument -w -r \
  -e speechModel ENGLISH_TINY \
  -e class org.furrysoftwarefoundation.fumokeyboard.SpeechHexagonTest \
  org.furrysoftwarefoundation.fumokeyboard.test/androidx.test.runner.AndroidJUnitRunner
adb -s YOUR_ADB_SERIAL shell am instrument -w -r \
  -e speechBackend hexagon \
  -e class org.furrysoftwarefoundation.fumokeyboard.SpeechWorkerTranscriptionTest \
  org.furrysoftwarefoundation.fumokeyboard.test/androidx.test.runner.AndroidJUnitRunner
```

The device test compares CPU and quantized transcripts and requires accepted NPU
results to increase on both cold and warm passes. The host-only ignored
`reference_quantized` test simulates the integer format to check quality; it is
not evidence of hardware execution.


Precision is saved separately for every model and passed explicitly to the Rust
`stream`/`transcribe` API. Settings exposes the queried driver capabilities,
including FP32/FP16 support, independently from supported Moonshine execution
paths. See [NPU.md](NPU.md) for the official API references, format contracts,
the sample capability matrix and backend/precision routing rules.
