# Development utilities

Before device work, follow the [device testing rules](../AGENTS.md#device-testing).
The ADB utilities require one approved target. Store its exact identity in
`.android-test-device.json` at the repository root. This file is ignored by Git.

```json
{"serial":"YOUR_ADB_SERIAL","manufacturer":"EXPECTED_MANUFACTURER","model":"EXPECTED_MODEL"}
```

The utilities hold the shared lock and check the requested serial, connection
state, manufacturer and model before running. Use the project environment

```sh
uv sync --project utils
uv run --project utils python utils/android_ui.py --serial YOUR_ADB_SERIAL --nodes
uv run --project utils python utils/android_ui.py --serial YOUR_ADB_SERIAL --screenshot android/build/reports/runtime/current.png
```

`android_ui.py` reads the selected device using ADB. Pass `--adb` to choose an SDK. It does not tap controls or change app data.
Screenshot output belongs in ignored build reports. Keep reusable helpers here,
with type hints; add dependencies to `pyproject.toml` instead of system Python.

Add packages with `uv add --project utils PACKAGE`. Reuse `utils/.venv`; do not
create temporary environments. Check types with `cd utils` then
`uvx pyrefly check`.

Python dictionary imports use `msgpack` for serialization. The Rust OpenWnn
exporter uses `rmp-serde`. The tools download individual AOSP files at pinned revisions
through `aosp_sources.py`, without cloning repositories.
`import_latin.py` downloads the seven Latin dictionaries;
`import_pinyin.py` imports the pinned Pinyin source lexicon;
`import_openwnn.py` exports Japanese words/POS connections; and
`extract_openwnn_romaji.py` extracts mappings from the pinned upstream Java table.
The Japanese dictionary export requires Rust, Cargo, libclang for generated
bindings and a host C compiler for the upstream reader. Run
`python3 utils/import_openwnn.py --check` to test the exporter and compare
both outputs to the shipped dictionaries without replacing either file.
See `../ime-engine/data/README.md` for exact regeneration commands and schemas.

## UniFFI build tool

`uniffi-bindgen/` is a pinned Rust development tool invoked by Android Gradle.
It generates Kotlin bindings from the compiled `ime-bindings` library metadata.
It is intentionally outside the portable engine's library workspace, contains
no input logic, and is never packaged in the app. Its target directory is ignored;
its Cargo lockfile is tracked. Both generator and runtime use UniFFI 0.32.1.

## Android accelerator diagnostics

The app's voice settings exposes a driver capability report using the native
`SpeechEngine.accelerator_capabilities()` API. This queries documented NNAPI
operation/type support without compiling or executing test graphs. A separate
killable process verifies integer execution once before enabling Hexagon.

Use the Android `SpeechProbeTest`, `SpeechHexagonTest` and
`SpeechWorkerTranscriptionTest` instrumentation tests for device validation.
They share the production Rust implementation; no duplicate standalone FFI probe
is maintained. See [speech NPU documentation](../ime-engine/crates/ime-speech/NPU.md)
and [validation commands](../ime-engine/crates/ime-speech/README.md).
