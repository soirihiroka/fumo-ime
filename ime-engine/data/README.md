# Portable dictionary data

`pinyin.msgpack` contains every entry from AOSP PinyinIME's
`jni/data/rawdict_utf16_65105_freq.txt` at commit
`49aebad1c1cfbbcaa9288ffed5161e79e57c3679`, converted without vocabulary filtering.
Each array record contains space-separated syllables, candidate text, source frequency and the
source GBK membership mark. Source licensing and notices remain in
`../licenses/PinyinIME-NOTICE`.

Regeneration downloads only the required files from AOSP Gitiles at the pinned
commits in `utils/aosp_sources.py`. It requires network access, but no Git clone
or submodules. Pinyin regeneration downloads the UTF-16 source lexicon:

```sh
uv run --project utils python utils/import_pinyin.py
```

For an offline Pinyin import, the existing positional `source destination`
arguments are also supported.

The runtime engine reads portable data and implements lookup and conversion in
Rust. It does not load the AOSP native decoder.

`latin/main_*.dict` are the seven unchanged AOSP LatinIME v202 dictionaries at
commit `127336e9f29d69607eab55982324b210279ae8c5`. They contain German, English,
Spanish, French, Italian, Brazilian Portuguese and Russian vocabularies. The
English source contains 165,544 entries. The [English supplement](latin/README.md#english-supplement)
adds 46,116 spellings when the Rust compiler builds the runtime dictionary. See `../licenses/LatinIME-NOTICE`.

Download the seven dictionary files from that revision:

```sh
uv run --project utils python utils/import_latin.py
```

`japanese.msgpack` contains 97,485 exported OpenWnn records at commit
`5067ec8ec5a80ab12218c961f9b083fbccc71b93`. Each array record contains reading, text, source
dictionary index, normalized frequency, left POS and right POS.
`japanese-connections.msgpack` contains 8,405 POS connection pairs.
`openwnn-romaji.msgpack` contains the complete 355-entry romaji table as pairs.
See `../licenses/OpenWnn-NOTICE`.

```sh
python3 utils/import_openwnn.py
uv run --project utils python utils/extract_openwnn_romaji.py
```

The OpenWnn importer downloads only the Japanese dictionary C file, nine reader
C files and six headers. The standalone Rust tool in `utils/openwnn-export`
uses libclang to generate bindings and the host C compiler for the upstream
reader. Rust traverses the compressed reading index, decodes UTF-16, extracts
the POS matrix, sorts and deduplicates records and serializes both assets.
Pass `--check` to run its tests and verify both outputs byte for byte.
Only the exported data ships in the Android app.
The romaji tool downloads only `Romkan.java`. Temporary Pinyin, Latin and romaji
downloads are removed after import; the OpenWnn build files remain under `target/`.

All `.msgpack` files are top-level arrays with positional records, UTF-8 string
values and native numeric fields. Python importers use the `msgpack` dependency
in the reusable `utils` environment; Rust reads them through `rmp-serde`.
Regeneration was compared record-for-record with the previous TSV assets:
65,105 Pinyin entries, 97,485 Japanese records, 8,405 connections and 355 mappings
are unchanged. The runtime no longer parses TSV dictionary rows.

## Next-key model

The shared `ime-prediction::CharNGramModel` already trains an interpolated,
smoothed character trigram model from these bundled dictionaries. Latin uses
frequency-weighted lowercase words (excluding nonwords and flagged offensive
entries); Japanese uses kana readings and their romaji forms; Pinyin uses compact
readings weighted by dictionary scores. Models are cached per language/locale.
This is dictionary-derived within-word training, not a sentence corpus.

Next-key probabilities move shared horizontal borders between adjacent letter
keys in `ime-layout`. Each border uses only the relative likelihoods of its two
neighbors, using a smoothed likelihood contrast to divide the gap between
their visible keycaps. No keyboard-wide probability normalization is used.
Borders are clamped to that gap, so a hit region always contains its entire
visible keycap. Controls, spacers, split gaps, and row-spanning keys keep their
bounds. Geometry stays fixed during active gestures and is shared by hit testing
and the Android debug overlay. Visible keycaps, labels, and popup anchors use the
fixed base geometry. There is no second probabilistic reinterpretation after
selecting a key.
