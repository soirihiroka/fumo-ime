# Portable IME library

One Rust library processes Latin, Japanese, Chinese and Korean input. The host
owns its editor and UI; the engine returns composition, candidates and editor
operations. The portable API has no Android or JVM dependency.

## Shared implementation

| Crate | Responsibility | Consumers |
| --- | --- | --- |
| `ime-core` | Events, sessions, results, ICU locales and personalization policy | All languages and hosts |
| `ime-key` | Nested Latin, kana, digit, symbol, control and Unicode key identities | Hosts, geometry and prediction |
| `ime-session` | One event loop: apply action, recompute suggestions, publish composition/candidates/effects | Latin, Japanese, Chinese, Korean |
| `ime-prediction` | Shared weighted character n-grams and spelling proximity costs | Latin, Japanese, Chinese, Korean |
| `ime-composition` | Editable UTF-8 buffer, character movement/deletion, composition/commit operations | Latin, Japanese, Chinese, Korean |
| `ime-candidates` | Ranked deduplication, opaque candidate identities and stale-selection rejection | Latin, Japanese, Chinese, Korean |
| `ime-search` | Bounded lattice search with language-supplied edges, scores and transition rules | Japanese, Pinyin |
| `ime-storage` | Atomic MessagePack replacement, portable `fs4` writer locks and mutation replay across instances | Latin and CJK vocabulary/history |
| `ime-dictionary` | One user-entry format, vocabulary, shortcuts, contacts, learning counts and locale isolation | Latin, Japanese, Chinese, Korean |
| `ime-lexicon` | `fst` dictionary index and `strsim` edit-distance routines | Latin, Japanese, Pinyin |
| `ime-latin` | AOSP dictionary decoding, spelling/proximity scores, correction and word-boundary behavior | Unified engine |
| `ime-japanese` | Romaji/kana transforms, POS constraints and clause interaction | Unified engine |
| `ime-pinyin` | Syllable boundaries, incomplete spelling and partial phrase selection | Unified engine |
| `ime-korean` | Hangul composition, conversion and learning | Unified engine |
| `ime-bindings` | Generated foreign-language API and serialized engine access | Kotlin and other UniFFI hosts |
| `ime-engine` | Language coordination, settings/dictionary requests, Rust API and C ABI | Host adapters |

The language crates call these shared implementations. They do not carry copied
versions of the editing buffer, candidate list, search loop or persistence code.
Scores and key behavior remain language-specific: Japanese clause conversion and
Pinyin partial-prefix selection have different semantics.

The optional `context-prediction` feature loads the existing RWKV runtime on
demand. The Rust [predictor](src/context.rs) reuses a recurrent state only for
matching token prefixes. Cancellation invalidates partially evaluated state.
[Model setup](../utils/prediction/README.md) is separate from the build.

## Interfaces

`ime-bindings` exports a UniFFI `InputEngine` object with typed
`request(Request) -> Response` calls and generated error handling. Contracts are
annotated at their Rust definitions behind optional `bindings` features; no
parallel Kotlin schema is maintained. ICU locales map to `java.util.Locale`.
UniFFI manages native handles; a Rust mutex serializes access. Engine requests
persist changes before returning. Kotlin closes the generated object when done.
The standalone C ABI below is available with the explicit `c-api` feature.
Android uses UniFFI and leaves `c-api` disabled, allowing renderer libraries to
discard decoder code and dictionary assets they never call.

Build Kotlin/Android through Gradle's `:ime-bridge:generateBindings`, which
cross-compiles the library and generates sources in the ignored build directory.
The pinned generator under `../utils/uniffi-bindgen` is a development tool only.

Rust hosts use `ImeEngine::new` and `request(Request)` to receive a typed
`Response`. `None` storage is memory-only; a directory enables persistence.
Locale values use `icu_locale_core::Locale`. Settings and spellcheck requests
preserve the active editor's composition.

`EngineSettings` is defined once in `ime-core`, with one flat `Configure`
payload for every language. The shared event loop applies suggestion visibility,
candidate limits and next-word suppression; all decoders use the same
personalization policy. Android supplies actual preference overrides, and Rust
owns defaults. There is no nested language-specific settings object. Linguistic
conversion and word-boundary rules remain in the appropriate decoders.

The library builds as `rlib`, `cdylib` and `staticlib`. Exporting the standalone
C ABI requires `--features c-api`; the default Rust build exports none of its
`fumo_ime_*` symbols. Keep this feature disabled in `ime-render` and
`ime-bindings` dependencies. The public C header is
[`include/ime_engine.h`](include/ime_engine.h): create a handle, send requests,
free each returned byte buffer, and destroy the handle. ABI version 2 uses
MessagePack maps (`rmp-serde::to_vec_named`) with the Rust enum field names;
responses are maps containing `Ok: response` or `Err: message`. Binary buffers
carry an explicit length and may contain NUL bytes. Callers serialize access to a handle. Independent handles
may share a storage directory without overwriting each other's changes.

All strings are UTF-8. Composition/selection offsets are UTF-8 byte positions;
deletion and cursor movement count Unicode scalar characters. Hosts own any
platform encoding conversion. The Android adapter lives in `../android/ime-bridge`. It uses generated UniFFI
Kotlin types; there is no hand-written JNI or JSON protocol codec.

Physical keys use `Request::Press { key, uppercase, x, y }`. Latin key identity
is independent of case; layout modifiers stay in the host. Semantic editor events
and multi-character insertion use `Request::Input`. Both enter one event loop.
Each update includes typed next-key probabilities. With measured key geometry,
touch prediction only adjusts ambiguous adjacent boundaries; center taps retain
their key. Visible key sizes stay unchanged. Direct/password editors bypass
composition, prediction and learning through a common handler.

Converted lexicons, romaji mappings, POS connections and persisted vocabulary/
learning use MessagePack. The seven existing compact Latin `.dict` files remain
binary source data. No legacy data is imported. Existing legacy files remain
untouched; persistence reads and writes only the current MessagePack format.

```sh
cargo test --manifest-path ime-engine/Cargo.toml --workspace
cargo clippy --manifest-path ime-engine/Cargo.toml --workspace --all-targets -- -D warnings
cargo build --manifest-path ime-engine/Cargo.toml
```

For a standalone C library and its integration tests, run:

```sh
cargo build --manifest-path ime-engine/Cargo.toml -p ime-engine --release --features c-api
cargo test --manifest-path ime-engine/Cargo.toml -p ime-engine --features c-api --test messagepack_ffi
python utils/test_c_api.py --release
```

The Python command builds the explicitly enabled host library, runs the Rust
MessagePack boundary test, compiles `tests/c_abi.c` against the public header and
shared library, then runs the resulting C executable. It uses the host Rust
target even when Android cross-compilation is configured; `--offline` is optional.
The C test is opt-in and the default workspace tests skip `messagepack_ffi`.
`tests/c_abi.c` is a native host integration test of the exported ABI. Dictionary
import tools live in `../utils`; the library has no executable target. See
[`data/README.md`](data/README.md) for source revisions and regeneration commands.

The complete source vocabularies are retained. The pinned Latin dictionaries
contain no encoded bigrams. Next-word predictions use learned context and word
frequencies.
