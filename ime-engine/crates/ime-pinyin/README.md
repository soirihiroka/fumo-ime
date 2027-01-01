# Native Chinese input methods

`PinyinEngine` supplies these explicit schemes through `ChineseInputMethod`:

| ID | Method | Input | Bundled vocabulary |
|---|---|---|---|
| `qwerty` / `pinyin` | Full Pinyin | Latin spelling; `v` represents ü | AOSP PinyinIME for Simplified; McBopomofo readings for Traditional locales |
| `pinyin9` | Nine-key Pinyin | Ambiguous 2–9 keys | The same locale-appropriate phrase vocabulary |
| `zhuyin` | Standard Zhuyin | All 37 Bopomofo symbols and tone marks | McBopomofo, including Traditional phrases |
| `zhuyin9` | Nine-key Zhuyin | Nine explicitly displayed phonetic groups | McBopomofo |
| `shuangpin` | Xiaohe double Pinyin | Initial/final two-key syllables | Locale-appropriate Pinyin vocabulary |
| `cangjie` | Cangjie 5 | Letter codes with native root labels | Cangjie5 full code table |
| `quick` | Quick / Sucheng | First and last Cangjie codes | Derived mechanically from Cangjie5 |
| `wubi` | Wubi 86 | Wubi letter codes | rime-wubi Wubi86 |
| `stroke` | Five-stroke input | 1 horizontal, 2 vertical/hook, 3 left-falling, 4 dot/right-falling, 5 turning | cnchar simplified and traditional stroke sequences |
| `q9` | Imported nine-feature code table | 1–9 code sequences | Requires a user-provided compatible table |

Code lookup, segmentation, completion, candidate selection, cursor editing and
personalization run in Rust. UTF-8 source positions are preserved when internal
phonetic codes differ from displayed Bopomofo. Explicit tones filter incompatible
readings. Partial selection consumes only the selected reading prefix.
Non-Pinyin schemes namespace learned readings so identical shape/phonetic codes
do not leak learning between schemes. Private sessions do not learn selections.

Inactive Chinese engines do not parse dictionaries. Alternate dictionaries are
loaded on demand and the process cache retains at most two. Ambiguous prefixes
of up to three keys use a bounded, pre-ranked frontier instead of enumerating all
prefix completions on each input event. Exact-code schemes use ordered groups
and binary-search prefix ranges; only fuzzy full Pinyin builds an FST. The
short-prefix frontier is built with bounded borrowed heaps, avoiding repeated
String clones and sorting during activation. Alphabet-code swipe dictionaries are
scoped to their method and script; Zhuyin/T9/stroke/Q9 use direct native keys.

## Compiled next-key model counts

The bundled Chinese schemes use twelve compiled weighted trigram models (390,450
bytes combined), with a two-model decoded cache. Loading a hit model does not
open its conversion dictionary or collect training samples. Locale-aware full
Pinyin, Pinyin9 and Xiaohe have separate Simplified/Traditional assets; other
schemes use their actual native input alphabet. Q9 remains dynamic and trains
its imported table. `ime-engine/src/prediction.rs` selects prepared Chinese models
before invoking the decoder-samples callback.

Regenerate with `python3 utils/compile_chinese_key_models.py`. The output's
`sources.json` records all model/source/generator hashes and MIT/Apache notices.
All twelve models are tested for exact equality with live decoder training.
Canonical integer source frequencies avoid a platform-dependent log/exp
round-trip when collecting weights. This removes dictionary collection/training
from profile startup; conversion dictionaries still initialize lazily on their
first actual conversion request on the engine worker.

## Data provenance

Regenerate with `python3 utils/import_chinese_methods.py`. The importer uses only
Python's standard library, downloads exact pinned files, and emits deterministic
positional MessagePack arrays. Full source URLs, SHA-256 hashes, record counts and
upstream commits are in `ime-engine/data/chinese-methods-sources.json`.

- [McBopomofo](https://github.com/openvanilla/McBopomofo), commit
  `1cb01763f09dd72290021b7d880e668c59d02f82`, MIT: 172,506 phonetic entries and
  1,417 Bopomofo-to-Pinyin syllable mappings. Full notice:
  `ime-engine/licenses/Chinese-bopomofo-LICENSE`.
- [Cangjie5](https://github.com/Jackchows/Cangjie5), commit
  `c9b64e77951cba48bdfa5de8eaedd1a908666b9b`, MIT: 132,441 code entries.
  `Chinese-cangjie-LICENSE`.
- [rime-wubi](https://github.com/kingzcheung/rime-wubi), commit
  `ee57fa7832ee1f3459eca8bc17d36aa246e16340`, Apache-2.0: 89,260 Wubi86 entries.
  `Chinese-wubi-LICENSE`.
- [cnchar](https://github.com/theajack/cnchar), commit
  `b8397db3e08e88ebbf8acf92b5cbab1a7e4c1550`, MIT: 9,504 stroke sequences;
  detailed stroke letters are converted to the five input categories.
  `Chinese-stroke-LICENSE`.

## Q9 coverage and setup

The vendor's [published shape-method description](https://www.q9tech.com/web10/page.php?c=132)
uses nine feature classes, a component choice, and (for split characters) an
upper-right feature. Its [stroke method](https://www.q9tech.com/web10/page.php?c=135)
also has auxiliary components and structural rules. These are distinct from
ordinary nine-key Pinyin and five-stroke input.

This repository does **not** contain a verified redistributable vendor Q9 code
table or component artwork. The `q9` scheme is an explicit imported-code-table
runtime, and does not claim turnkey compatibility with every vendor Q9 export or
its dynamic component menus. Activating it before import returns a setup error;
it never silently substitutes another method.

In Languages & input → Chinese code tables, choose a UTF-8 TSV with lines:

```
code<TAB>text[<TAB>positive-weight]
```

Codes contain 1–9, up to 16 digits. Blank lines and `#` comments are allowed.
The import is validated before atomic replacement, persists next to the Chinese
user dictionary as `q9-table.tsv`, and is limited to 64 MiB. Replacing a valid
file with malformed input leaves the previous table intact. The decoder tests
use explicitly synthetic fixture codes solely to verify this importer/runtime.

## Validation

```
cargo test --manifest-path ime-engine/Cargo.toml -p ime-pinyin
cargo test --manifest-path ime-engine/Cargo.toml -p ime-layout --test chinese
cargo test --manifest-path ime-engine/Cargo.toml --release -p ime-pinyin native_candidate_latency_audit -- --ignored --nocapture
```

The latency audit measures warm native candidate updates for eight bundled
methods, separately from Android editor IPC and frame presentation. Host results
must not be reported as on-device timings.
