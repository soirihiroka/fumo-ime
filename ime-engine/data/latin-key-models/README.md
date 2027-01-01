# Compiled Latin next-key probabilities

`python utils/compile_alphabetic_key_models.py` compiles order-3 integer counts
from each bundled `LatinEngine::key_training_samples`. The 26 locale dictionaries
keep original source frequency weights and omit offensive/shortcut-only words.
Turkish sample casing uses I→ı and İ→i, including proper names. Every model's
input/output digests, sample count and generator versions are in `sources.json`.

The unified predictor decodes static counts instead of training at first Start.
Its combined Latin/Japanese cache holds at most two models, keyed by canonical
vocabulary rather than layout names or region aliases. English regional aliases,
Norwegian no/nb and Spanish regions share their dictionaries; pt-BR and pt-PT are
separate. Custom Latin/phonetic decoder sample APIs remain live and independent.

Full exact-count audit (intentionally opt-in because it trains all corpora):

```sh
cargo test --manifest-path ime-engine/Cargo.toml --release -p ime-latin key_model::tests -- --ignored
```

Fast default tests deserialize every locale, check normalization/aliases, and
protect custom-corpus and Turkish casing semantics. Unified predictor tests fail
if any bundled Start attempts to call decoder training samples. Corpus source
licenses and limitations remain those documented in `../latin/`.
