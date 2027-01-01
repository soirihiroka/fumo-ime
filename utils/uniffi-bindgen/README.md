# Kotlin binding generation

Gradle invokes the pinned UniFFI 0.32.1 generator from the Rust workspace.
The `fumoBindingExperiment` Gradle property selects a mode for both libraries.

| Mode | Kotlin output |
| --- | --- |
| `compact` (default) | Omit unused Rust future declarations for synchronous components |
| `none` | Generate unmodified upstream bindings |
| `trace` | Add Android Trace spans to upstream initializers |
| `omit` | Trace compact bindings |

The `kotlin-experiment` feature enables the custom generator. It uses UniFFI
component metadata to identify future symbols. Components with asynchronous
functions or callbacks retain all helpers. A Kotlin lexer checks declaration
boundaries and rejects missing or duplicate declarations. The generated code
keeps ABI checks, callback registrations and cross-component initialization.
Trace spans cover initialization and JNA registration.

Run the generator tests from the repository root with the Gradle tool cache.

```sh
CARGO_TARGET_DIR=ime-engine/target/bindgen-tools-release cargo test --release --locked \
  --manifest-path utils/uniffi-bindgen/Cargo.toml --features kotlin-experiment
```

The UDL fixtures cover synchronous calls, asynchronous functions and callbacks.
Generated bindings and the declaration report stay in ignored build directories.
