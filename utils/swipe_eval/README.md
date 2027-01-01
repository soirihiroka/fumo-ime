# Reproducible swipe-model evaluation

These are research tools, not an alternate production keyboard. Downloaded data,
models, generated ONNX graphs, predictions, timing summaries and scan results
must live in `/tmp/`, `models/`, or another ignored output directory. No benchmark
results belong in this source directory.

The candidate is Parth Parekh's MIT Compose Keyboard TCN. Its flat float32 weight
file has no executable checkpoint payload. `tcn.py` reconstructs the released
network with already-folded BatchNorm, checks the publisher's numerical fixture,
and reuses the pinned CTC beam. Optional dynamic-alphabet evaluation maps runtime
Unicode keys to that beam; it changes neither weights nor scoring constants.
The model emits a spatial DCT field and gate, with no learned parameter per key.
Key labels and the language lexicon are external to those weights.

Pinned inputs:

| Input | Revision / checksum | Terms |
|---|---|---|
| [Compose Keyboard source](https://github.com/xxparthparekhxx/keyboard/tree/01cc732a04bf2c9c5aba45b12bf40d5efd25adbf) | `01cc732a04bf2c9c5aba45b12bf40d5efd25adbf` | MIT |
| [TCN checkpoint](https://huggingface.co/xxparthparekhxx/compose-keyboard-swipe-encoder/tree/409f7ae27dc8de8af4ecc8ba9fb12a770b5b1ed6) | `d569395f022496a7dd4ae6cb4199306a2ed2f0a0957f9423fd8e249d53b58e9d` | MIT model card + source licence |
| [FUTO human gestures](https://huggingface.co/datasets/futo-org/swipe.futo.org/tree/d71bf5fd7f45b3e7c2ed2d76a21b0dbd3b4ba566) | `d71bf5fd7f45b3e7c2ed2d76a21b0dbd3b4ba566` | MIT data; licence retained |
| FUTO test file | `d4e42e34ced1cae925a5ec94672bdaf48b4532598a1e39d72884f9c7b588721e` | Same dataset |

`prepare.py` verifies checksums, retains licences and prepares a deterministic
2,000-record English sample uniformly spanning the 49,970-record official test
split. It retains the raw sample and an explicitly labelled runtime sample.
All observed path points enter the runtime collector; when an input exceeds
257 points, native-style endpoint-preserving compaction bounds the stream.
Timestamp sorting and original point counts remain in the manifest. Optional
`--transfer` prepares separate Spanish, French and German samples from swipe-5.
Those are transfer tests for this TCN, whose published training uses swipe-1
train/dev. They are **not** held-out tests for models trained on swipe-5.

Scoring uses the shared validity contract in `common.py`: reject skip sentinels,
nonfinite/out-of-range coordinates, insufficient points, invalid duration and
non-glide word lengths. Report all-row and valid-row denominators explicitly.
Lowercase NFC comparison trims boundary sentence punctuation; internal
apostrophes remain meaningful. OOV is reported against both the source lexicon
and any decoder's narrower effective vocabulary. Displayed top-k and supplemental
source-lexicon-only, deduplicated top-k are separate measurements. Session IDs
are anonymous collection sessions and cannot establish unique-person identity.

Reproduce from the repository root, choosing an ignored research directory:

```sh
python3 utils/swipe_eval/prepare.py --directory models/swipe-research/shared
cargo run --manifest-path ime-engine/Cargo.toml --release -p ime-latin \
  --example evaluate_real_swipes -- \
  models/swipe-research/shared/dataset/uniform-2000-runtime.jsonl \
  models/swipe-research/shared/dataset/qwerty.json \
  models/swipe-research/shared/fumo.jsonl \
  models/swipe-research/shared/fumo-en.tsv
python utils/swipe_eval/tcn.py \
  --source models/swipe-research/shared/tcn-source \
  --weights models/swipe-research/shared/tcn/swipe_encoder.bin \
  --parity models/swipe-research/shared/tcn/swipe_reference.bin \
  --dataset models/swipe-research/shared/dataset/uniform-2000-runtime.jsonl \
  --layout models/swipe-research/shared/dataset/qwerty.json \
  --lexicon models/swipe-research/shared/fumo-en.tsv \
  --output models/swipe-research/shared/tcn-result.json
```

The Python evaluator needs CPU PyTorch and NumPy. ONNX export additionally needs
`onnx`, `onnxruntime` and `onnxscript`. The export tool emits only the TCN trunk;
native time resampling, Savitzky–Golay features, DCT sampling and the CTC beam are
outside that graph. Export parity and host timing do not prove Android latency.
Per-record `key_geometry` arrays in FUTO's normalized key format override the
fixed layout for independent datasets with varying keyboard geometry.

Run a `FUMOTCN1` fixture from `prepare_tcn_arm.py` through the keyboard's
Rust ONNX adapter. Supply the runtime library, graph and fixture explicitly.

```sh
cargo run --manifest-path ime-engine/Cargo.toml --release -p ime-gesture \
  --features onnx --example ort_trunk -- \
  models/swipe-research/libonnxruntime.so ime-engine/data/gesture-models/tcn-v1.ort \
  models/swipe-research/features.bin
```

The example prints the row number and inference time in microseconds as TSV.
It checks both coefficient and gate tensors after inference and fails on
nonfinite results or a maximum absolute error above 0.001. Timings include
the production adapter's buffer copies and checks. The old C++ benchmark
timed only the runtime call and used a different optimization setting.

The Rust example's optional `--locale TAG --dictionary PACKED_PATH` supports
locale-matched baselines and lexicon export. It infers the initial key from the
observed physical touchdown, never from the expected word, uses private sessions,
and disables personalization and offensive filtering for a controlled vocabulary.
No word from the evaluation target list is added to any decoder vocabulary.

The source licences are retained in `licenses/`. FUTO's separately released model
weights and GPL inference library are not used or fetched by these tools.

Local learning distinguishes bounded ordinary priors from explicit user mappings.
Only deleting the entire current swipe word and manually retyping a replacement
creates an explicit mapping; candidate acceptance does not. The whole normalized
trajectory must stay within mean-square distance 0.025 in key units. Old records
without provenance remain bounded priors. No history migration/reset is needed.

`ime-latin`'s ignored `neural_learning` integration tests require the pinned CPU
ORT shared library via `FUMO_ONNX_LIBRARY`. They cover persisted below-S THIS/HIS,
custom words, 32-step capacity fallback, case/suffix, manual rewrite and cancellation.
The ignored `calibration_audit::heldout_zero_prior_and_training_only_history` test
accepts `FUMO_CALIBRATION_{INPUT,BASELINE,DEVELOPMENT,LAYOUT,OUTPUT}` file paths; it
checks an unmodified empty-history ordering and compares a fixed development-only
history with the bounded full-CTC candidate union. Outputs belong in ignored paths.
