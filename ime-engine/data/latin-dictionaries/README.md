# Immutable Latin dictionaries

These 26 FUMOLT01 files contain every entry yielded by the source readers
for the 26 bundled vocabularies. English includes the [supplement](../latin/README.md#english-supplement)
after the original AOSP records. The earlier source-import caps (notably Romanian 225,000 retained from
1,125,204 upstream words) remain unchanged and are recorded in sources.json.
Norwegian `no` shares `nb.bin`; default/Brazilian Portuguese uses `pt.bin` and
European Portuguese uses `pt-PT.bin`.

Generate from the repository root:

```
python3 utils/compile_latin_dictionaries.py
```

Use `--locales en` for an English prototype or selected language codes for a
partial regeneration. The script compiles the source-data tool once, then runs
all selected locales sequentially without holding Cargo's build lock during
vocabulary generation. Android builds keep source-data disabled and borrow only
packed files; raw input dictionaries remain available for regeneration.

Each source entry retains original UTF-8 spelling, locale-aware folded spelling,
original scalar length, full frequency, offensive/not-word flags, every whitelist
expansion and every contextual link. The original v202 reader handles the
codePointTable remapping before compilation (including Russian); the receipt
records every original header field and codePointTable length. Compact source
counts/flags/shortcuts are checked against the existing immutable import receipt.
English adds [continuation counts](../latin/README.md#english-continuation-counts)
after importing the source words. The compiler resolves words against the
dictionary and quantizes each count
with `round(16 * log2(count + 1))`. Prediction and completion read up to 64 links per history.
Ambiguous contractions use the complete rows to check both spellings.
Four-byte history keys retain the original
AOSP bigram format. Eight-byte keys concatenate two big-endian IDs for
trigrams. Both use the same data section and older readers can still look
up single-word histories.
Nine-byte keys use an initial 0xff followed by two big-endian word IDs for
case-sensitive word pairs. Their values store the UTF-8 pool offset in the
high 32 bits and the byte length in the low 32 bits. These entries share
the FST with continuation rows and leave their weights and IDs unchanged.
Older dictionaries without case pairs still provide single-word spellings.

The binary starts with FUMOLT01, u32LE entry count/max_extra, and 14 pairs of
u64LE absolute offset/length. Sections are: UTF-8 pool; 13-byte word records;
folded-word FST; grouped source IDs; apostrophe-stripped contractions FST;
gesture all-prefix FST; gesture terminal FST; gesture initial FST; top 64 safe IDs;
top 64 all valid IDs; shortcut FST/data; bigram FST/data. FST ID keys use u32BE.
Word records store original/folded pool offsets, byte lengths, original scalar
length, frequency and flags. Strings are interned. Group values inline a single
source ID or point to count+u32LE ID lists in original source order.

Gesture prefix outputs preserve original trie node IDs, including root 0, so the
runtime can preserve beam pruning/tie order. Initial/terminal word IDs retain
source order. Common lists preserve frequency order and source-ID ties; the
runtime retains its complete fallback for requests above 64 results.

`sources.json` records exact raw/packed and per-section SHA-256 values, full
upstream metadata, frequency histograms, entry/flag/shortcut/bigram counts,
gesture/spelling counts, generator hashes and the AOSP Apache-2.0 and HPLT CC0-1.0 provenance.
The receipt also records the total packed size. They trade some disk/virtual address
space for removing whole-dictionary parsing, trie/FST construction and large
heap allocation from first input. Normal operation borrows strings and entries
and keeps only two selected dictionary handles.

The shortcut FST also contains two disjoint six-byte namespaces after all u32
shortcut keys: `ff ff ff ff ff 00` plus generic lowercase output maps every case
variant to its source IDs; `ff ff ff ff ff 01` plus a folded prefix maps the union
of the exact top 128 distinct outputs for safe/all-valid rankings. Every one/two
scalar prefix and every deeper prefix with more than 128 source completions is
indexed. There is no depth cutoff (the current corpus reaches 12 scalars).
Unindexed prefixes have at most 128 raw completions; indexed all-invalid prefixes
retain an explicit empty list. The 14,047 extra deeper frontiers add 7,136,952
bytes across all 23 files.
Runtime still adds complete spelling, contraction, whitelist and personalized
exceptions and restores legacy ordering before scoring. No vocabulary is removed.

The gesture-initial FST retains every original initial key and adds sentinel
`ff ff ff ff ff`, plus `ff ff ff ff ff 01` + UTF-8 initial + NUL + UTF-8 endpoint.
Each endpoint group contains only IDs already eligible in the legacy initial
list, including both final and last non-apostrophe normalized characters. Runtime
uses the existing exact endpoint-distance test to choose groups; legacy/custom
sources retain the full scan fallback. These extensions preserve the binary
header/section format and are ignored by older readers.
