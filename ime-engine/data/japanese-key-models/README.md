# Compiled Japanese next-key probabilities

One immutable order-3 model retains exactly the existing weighted romaji plus
kana reading samples for every Japanese layout. It is compiled by
`python utils/compile_alphabetic_key_models.py`; source, generator and output
hashes and the 167,838 weighted sample count are recorded in `sources.json`.

The predictor loads compiled counts at Start and shares one model identity across
QWERTY, 五十音, kana12, Godan, JIS and locale aliases. It does not open conversion
vocabularies or romanize/train the full lexicon solely for hit priors. Kana cycling,
reverse cycling, voicing and exact kana input use the actual decoder reading;
rendered katakana/halfwidth positions map back to the reading caret where exact.

The OpenWnn source vocabulary and counts remain Apache-2.0 with its retained NOTICE.
An opt-in full equality audit is available with:

```sh
cargo test --manifest-path ime-engine/Cargo.toml --release -p ime-japanese key_model::tests -- --ignored
```
