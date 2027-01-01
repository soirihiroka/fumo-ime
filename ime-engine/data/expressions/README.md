# Offline emoji and kaomoji suggestions

These catalogs are offline source inputs for immutable `ime-emoji` lookup tables. `ime-session` supplies matching,
shortcode composition, and candidate replacement to Latin, Japanese, and Pinyin.
Nothing is downloaded or parsed from disk while typing.

Each non-comment line is a literal expression, one TAB, then a JSON dictionary:

```text
🍎	{"en":["apple"],"ja":["りんご"],"zh":["苹果"],"aliases":["ringo","pingguo"]}
```

Keys identify keyword languages (`en`, `ja`, `zh`, `zh-Hant`, `he`, `ar`, `hi`); `aliases` holds
shortcuts, romaji, and toneless pinyin. Values are arrays of strings. A leading
`#` marks a comment. The expression may contain spaces, backslashes, combining
characters, or joiners; it is preserved exactly. Tabs/newlines in keywords use
JSON escapes. Expression fields cannot contain tabs or newlines.

The generator parses JSON and builds alias/name indexes offline. Runtime queries
borrow immutable packed tables without parsing catalogs or constructing indexes.
Matching is case
insensitive, folds katakana to hiragana, and supports keyword prefixes. Plain
ASCII input needs three characters; colon input can search after one character.
Exact gemoji shortcodes take priority: `sob` / `:sob` / `:sob:` offer 😭.
The typing strip reserves the first two choices for words. Complete names,
shortcodes and keywords can use the last column for up to two emoji. The
ranking considers the proposed correction, the quick-access ordering and
the breadth of the decoder's continuation table. Broad prefix matches such
as `app` for both apples remain available by scrolling. Explicit shortcodes
and picker search retain their original lookup order.

Suggestions never automatically replace words with expressions. Selecting
an expression replaces the current composition, including leading/trailing
colons, without adding a space or learning a word. A two-word name or
shortcode such as `ice cream` can replace both words when selected at the
end of the active second word. With a trailing space, selection appends the
emoji instead. The original word boundary must match the name or shortcode
for a replacement spanning committed text.

Kaomoji are available through moods (`happy`, `うれしい`, `kaixin`, etc.),
`kaomoji` / `かおもじ` / `颜文字`, A岛 source aliases such as `wulian`, and collection
aliases `adao` / `a岛` / `cia` / `fbi`. Numbered aliases such as `adao001` and
`cia001` make every face reachable even with a short candidate list. Mood tags
are initial associations based on face features and source descriptions, not
an authoritative translation of every face.

## Sources

- Emoji names and shortcodes: the existing `emojis` 0.9 dependency, incorporating
  [GitHub gemoji](https://github.com/github/gemoji).
- Multilingual keywords: [Unicode CLDR JSON 48.0.0 annotations](https://github.com/unicode-org/cldr-json/tree/48.0.0/cldr-json/cldr-annotations-full/annotations),
  English, Japanese, simplified/traditional Chinese, Hebrew, Arabic and Hindi. Non-emoji annotations
  are excluded at load time. License: `../../licenses/Unicode-CLDR.txt`.
- All 87 A岛 entries and original shortcuts: [SnowOnion's Adao collection](https://github.com/SnowOnion/Adao-kaomoji-for-sogou-pinyin-input-method/tree/7a8f05d24db9cbd69917131548b6de297591172d).
  License: `../../licenses/Adao-MIT.txt`.
- User-supplied Japanese faces from [Japanese style Faces](https://wikileaks.org/ciav7p1/cms/page_17760284.html).
  `cia` names this source; `fbi` is an additional user-requested lookup alias.
  Prose captions are excluded, identical faces are merged, and the source's
  malformed replacement-character entry is omitted.

Regenerate from the repository root with:

```sh
uv run utils/import_expressions.py
```

The importer's pinned development dependencies generate romaji and pinyin;
they are not needed to build or run the keyboard. Edit the importer for durable
keyword changes, then regenerate the checked-in catalogs.

## Immutable indexes

After editing/regenerating these source catalogs, run:

```sh
python3 utils/compile_expression_indexes.py
```

The generator-only `ime-emoji/compile-expressions` feature writes
`ime-engine/data/expressions-packed/` and records source, generator, dependency,
license and payload SHA-256 values in `sources.json`. Product builds leave that
feature disabled, so the raw JSON catalogs are not embedded alongside indexes.
The packed form preserves every normalized alias, ordered expression ID,
name-group word and shortcode behavior. The total size of its five immutable payloads is
recorded in `sources.json`; queries need no eager warmup. Exhaustive alias-prefix and English
name/multiword ranking are checked against the original parsed indexes at
limits 1/8/48/4096. The `emojis` package license is
`(MIT OR Apache-2.0) AND Unicode-3.0`; the selected MIT and Unicode notices ship
as `Emoji-Engine-MIT.txt` and `Emoji-Unicode-3.0.txt` under `ime-engine/licenses`.

Hebrew, Arabic and Hindi annotations can be updated independently with
`python3 utils/import_native_emoji_keywords.py`, preserving all other keywords
and face catalogs. `native-sources.json` records pinned CLDR URLs, SHA-256 values
and counts. The Rust picker shares this packed keyword index with suggestions,
so native-script searches work offline without sending a query to Android or a
server. Only Unicode emoji enter its results; kaomoji remain separate suggestions.
