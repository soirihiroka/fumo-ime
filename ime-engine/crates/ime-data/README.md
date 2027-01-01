Language data is separate from the Android native libraries. The generated
`data/language-packs/catalog.json` pins every original file, compressed download,
and complete pack revision. The source vocabularies, original provenance
receipts, and licenses remain unchanged. Hosts and offline generators retain
compile-time source bytes by default.

Run `python3 utils/build_language_packs.py` from the repository to produce the
small tracked catalog and ignored `dist/language-data` static assets. Every gzip
is checked by decompressing and hashing its complete original bytes. Assets are
content-addressed and stay below Cloudflare Pages' individual asset limit.

The Android downloader sets `FUMO_LANGUAGE_DATA` to its dedicated private data
root. It validates compressed and raw SHA-256/size, fsyncs a temporary object,
makes it read-only, and atomically renames it to `objects/<sha256>`. Only after all
pack objects are installed does it atomically publish `packs/<id>.ready`, whose
exact contents are `<catalog pack revision>\n`. Norwegian `no` uses `nb`; Brazilian
Portuguese uses `pt`, and Portugal uses `pt-PT`. Chinese methods share `zh`.

`language_ready_for(language, locale)` runs on the decoder worker, checks that
receipt, and verifies immutable original objects. Missing/corrupt data is never
cached as success or as a permanent failure. Missing Latin data uses a separate
empty decoder with no storage, preserving Unicode typing, deletion, and spaces.
Japanese romaji/kana, Chinese preedit, and Korean Hangul continue through their
built-in composers without missing lexicons, swipe models, key prediction, or
automatic learning. A subsequent Start activates the original complete decoder. Japanese or
Chinese email layouts use basic Latin if English data is absent; they do not
implicitly load or download it.

Mapped data remains read-only and SHA-verified. Mappings are retained for process
lifetime because existing packed codecs expose static borrowed strings and FST
slices; replacing/deleting an object cannot invalidate those references. No full
corpus heap copy is made. Objects must never be edited in place.

`cargo test -p ime-data` tests provider failure/recovery. The opt-in host-only
`cargo test -p ime-engine --features external-language-data --test language_packs`
exercises the actual external-provider branch, basic typing, partial/wrong
receipts, selection-only installation, Japanese/Traditional Chinese/Korean
decoding, and normal English activation. The default Android build needs no
extra feature flag.
