# FUMO Keyboard

FUMO is an Android keyboard for Latin-script languages, Japanese, Chinese and
Korean. The Rust engine handles composition, correction, swipe decoding,
personalized suggestions and offline context prediction. Android connects it
to the editor and manages settings, permissions and background work.

## Build and test

See the [Android setup guide](android/README.md) for SDK, NDK and Rust targets.
From the repository root, build the debug APK and run the host tests with

```sh
./android/gradlew -p android :app:assembleDebug
cargo test --manifest-path ime-engine/Cargo.toml --workspace --locked
./android/gradlew -p android :app:testDebugUnitTest :ime-bridge:testDebugUnitTest
```

See [device testing](AGENTS.md#device-testing) before running any live tests.

## Project guide

- [Rust engine and public APIs](ime-engine/README.md)
- [Native layout and rendering](ime-engine/crates/ime-render/README.md)
- [Dictionary sources and regeneration](ime-engine/data/README.md)
- [Speech recognition](ime-engine/crates/ime-speech/README.md)
- [Development utilities](utils/README.md)
