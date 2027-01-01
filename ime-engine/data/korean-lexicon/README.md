# Offline Korean input data

The shipped tables derive only from Open Korean Text's Apache-2.0 entity
frequency list and its explicit profane-word list. Pinned URLs, byte sizes,
checksums, source selection and output checksums are in `sources.json`.
The original compressed source is retained under `source/`; its full licence is
`ime-engine/licenses/Korean-OpenKoreanText-Apache-2.0.txt`.

`words.bin` borrows UTF-8 words and weights without allocating word objects.
`prefix.fst` indexes physical jamo prefixes, including incomplete syllables, into
ranked IDs in `completions.bin`. The key n-gram and geometric fallback code models
are compiled offline. Korean composition and future neural spatial recognition
consume jamo/Dubeolsik code sequences through the Korean transducer, independently
of English word recognition.

Regenerate and verify with `python3 utils/compile_korean_data.py --check` from the
repository root. This source package excludes the upstream Wikipedia-title noun
list and imports no GPL runtime or dictionary. Word weights remain the upstream
entity-frequency weights; there is no assertion of a complete Korean morphology
or contextual language model.
