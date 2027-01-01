# Borrowed Japanese conversion lexicon

`lexicon.bin` is generated from the pinned AOSP OpenWnn MessagePack source tables
by `python utils/compile_japanese_lexicon.py`. `sources.json` records raw inputs,
generator hashes, license, record counts and output SHA-256. There are 83,919
retained lexical/POS records and 83,282 kana prefixes; no vocabulary is discarded.

The binary contains a UTF-8 string pool, fixed 32-byte lexical records, borrowed
kana and romanized FSTs with candidate-ID tables, sorted POS connection pairs,
and pre-ranked unique candidate frontiers for each kana prefix. Each frontier
contains up to 64 candidates, with exactly the source implementation's ranking
and tie order. Requests above 64 use the complete exact index and keep the full
public API behavior. Exact conversion and typo matching preserve POS alternatives.

Runtime construction reads only section descriptors and FST metadata. It performs
no MessagePack decoding, whole-vocabulary string allocation/romanization, sorting
or index building. Candidate strings are materialized only when returned.
Raw source assets are compiled only with the explicit `source-data` feature, used
by offline generators and integrity audits. Android must leave that feature off.

Validation compares every packed lexical record and training sample against the
source decoder, all POS pairs, exact conversion, prefix ranking (limits 0/1/6/48/
64/80), kana/romaji typo matches, and all existing Japanese editing/conversion tests.
A fresh-process audit executable is available with:

```sh
cargo run --manifest-path ime-engine/Cargo.toml --release -p ime-japanese --example profile_japanese_cold
```

It reports shared expression-index warmup separately, matching `ImeEngine::new`,
then construction, empty-session start, first kana, remaining reading and explicit
conversion. `--features source-data` runs the authoritative source implementation
for comparison. Host timings are not device evidence; the same executable can be
cross-compiled and run in a fresh Android process after other device profiling ends.
