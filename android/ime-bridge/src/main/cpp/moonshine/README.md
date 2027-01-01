Fumo's Moonshine/QNN adapter
===========================

`utils/build_moonshine.py` builds original Moonshine 0.1.6, commit
`d8d8fa29d05ca67441a7719e70099f9f48917a93`, against one official full ONNX Runtime
1.29.0. The source archive and AAR are SHA256-pinned in that helper. Its patch
changes provider registration, a transcriber-owned encoder adapter, diagnostics
and environment lifetime, without changing original preprocessing, weights,
token decoding, or contextual biasing.

Runtime dependencies come from Maven Central:

| Artifact | Version | SHA256 of published AAR |
| --- | --- | --- |
| `com.microsoft.onnxruntime:onnxruntime-android` | 1.29.0 | `e97540ca78fe36f6fe2013f82843414fb843b6c7681fb04644cba5e1406662dd` |
| `com.qualcomm.qti:onnxruntime-android-qnn` | 2.7.0 | `ecd36df222e2a947ceb13bdd6fec181d1f1841b40379e21ce519830f2fbd562a` |
| `com.qualcomm.qti:qnn-runtime` | 2.51.0 | `6388face1d5aa5e8958d745e5a547e92b5bec6fc332dfb1b438b1e17ffa02861` |

The supported version tuple is documented by QNN EP tag v2.7.0, commit
`9d7bc6621895d691eecb3609bdcc1dfa14f8c660`:
https://github.com/onnxruntime/onnxruntime-qnn/blob/9d7bc6621895d691eecb3609bdcc1dfa14f8c660/docs/execution_providers/QNN-ExecutionProvider.md

The plugin/Moonshine/ORT wrappers are MIT. Qualcomm's runtime has separate,
proprietary AI Stack terms: section 1(iv) permits royalty-and-fee-free object-code
redistribution incorporated in an application, with the original notices
retained under section 2(b); it does not permit standalone SDK redistribution.
It does not relicense Fumo's source. Unmodified vendor LICENSE.pdf and NOTICE.txt,
plugin MIT/third-party notices and ORT notices are packaged as application assets
from `ime-engine/licenses/`. Download pages distribute the complete application.

The explicitly selected experimental adapter registers the genuine QNN plugin
in Moonshine's own OrtEnv and selects an actual NPU device with `libQnnHtp.so`.
Only the validated English Tiny encoder bucket options append that provider;
all original `.ort` sessions remain CPU. The shipped four graphs share unchanged
original tensor bytes and accept a runtime valid-frame count. N divisible by four
and at most512 follows the smallest sufficient bucket; other models/shapes and
accelerator failures use the untouched original CPU encoder. Successful, finite,
consumed HTP results are counted separately from original CPU fallback. Zero
consumed HTP results report ONNX CPU, even if a bucket compiled successfully.
QNN arithmetic is backend-managed FP16 plus CPU operations, not an INT8-math or
old-runtime output-identity promise. The model's original weights remain quantized.

Each owner keeps at most four lazy sessions, releases them before its borrowed
OrtEnv/CPU sessions, and resets per-utterance counters without losing explicit
owner totals for a multi-utterance recording. Compiled contexts use a private
eight-entry/256MiB cache, active leases, SHA-checked complete atomic publication
and the public ORT compatibility API. The opaque compatibility text includes
actual HTP information; both supported statuses1/2 are retained honestly,
while unknown/not-applicable/unsupported/error results are cache misses. Cached
reopening still includes driver startup costs and is not warm inference.

The Rust crate `ime-engine/crates/ime-qnn-cache` owns the v1 on-disk format,
locking, validation, staging, crash recovery and eviction. The encoder passes
the process-lifetime callback table via `fumo_qnn_set_encoder_config_v2`.
The C++ wrapper in `fumo-qnn-cache.h` holds one opaque lease per session.
It ends compilation before releasing the shared read lock and destroys the
lease after the ORT session. Keep the table in sync with `src/bridge.rs` and
version the config symbol again if its binary layout changes.

Compiled graph assignment counts describe nodes/partitions, not their share of
full STT compute; cached EPContext nodes differ from source-graph nodes. Per-session
execution profiles are diagnostic-only (`FUMO_QNN_PROFILE=1`, bounded retention)
and independently show which providers actually ran. Ordinary dictation writes
no execution profiles. Discovery alone does not validate speech or establish a
speedup. Automatic mode retains original-model CPU ONNX. Experimental HTP can
change recognized words; its fixed-fixture quality results do not establish
general accuracy equivalence or superiority.

`SpeechQnnLanguageTest` compares the original installed Tiny model with shared-ORT
CPU inference, then requires real QNN execution events after session destruction.
`SpeechQnnWorkerTest` exercises complete progressive recognition, a new process
reopening contexts, and cancellation during actual preparation. Physical QNN
tests are opt-in via `enableQnnSpeechTest=true`; default device suites skip them.
They change no settings and perform no model downloads. Test timings, device
profiles, outputs and research artifacts belong in ignored build/research folders.
