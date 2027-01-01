# Japanese preedit sources

`godan-hiragana.tsv` is the Google Mozc Godan preedit table. Its BSD-3-Clause
license is in `MOZC-LICENSE.txt` and copied to the app's packaged license directory
as `ime-engine/licenses/mozc-godan-LICENSE.txt`. `sources.json` records the pinned
upstream revision, URLs and SHA-256 hashes. No Gboard proprietary code, icons,
dictionaries or models are used.

The native Godan layout follows Mozc's documented five rows of center letters
`A K H / I S M / U T Y / E N R / O * W`, including its directional voiced
consonants and vowel shortcuts. Fumo resolves these directional actions in Rust.
The conversion table is interpreted once through a cached prefix index.

The existing QWERTY romaji converter keeps its OpenWnn table. Direct-kana JIS and
五十音 inputs canonicalize kana and compose dakuten/handakuten without applying
romaji conversion to their key labels. The 12-key layout uses `KanaKey` for center
tap cycling and exact `Text` actions for directional flicks. Its cursor-right key
confirms a cycle, allowing consecutive identical kana. A 700 ms pause between
same-key taps also confirms the prior cycle using the physical event timestamps;
cancelled contacts leave that cycle intact. `Convert` produces Kanji
clauses when composing and inserts a space when empty.

`JapaneseEngine` construction and empty configuration/session updates do not
initialize `JapaneseLexicon`. The bundled corpus and its indexes are initialized
once, on the first actual Japanese lookup or explicit key-training request.
