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
Use the [keyboard compatibility checks](android/docs/keyboard-acceptance.md)
for editor, language, emoji and animation comparisons.

## Project guide

Write portable keyboard logic in Rust and Android integration in Kotlin.
The Android `src/*/java` directories contain Kotlin sources. Use the existing
UniFFI bindings between them. The [RWKV and ggml sources](android/ime-bridge/src/main/cpp/rwkv/FUMO-PROVENANCE.txt)
are pinned upstream inference dependencies. The [Moonshine adapters](android/ime-bridge/src/main/cpp/moonshine/README.md)
connect native speech sessions to ONNX Runtime and QNN. Their
[compiled context cache](ime-engine/crates/ime-qnn-cache/src/lib.rs) lives in Rust.
The [Linux encoder diagnostic](utils/qnn_probe/encoder-replay/src/lib.rs) also
uses Rust. The Moonshine integration tests and the external OpenSwipe comparison
driver directly exercise C++ interfaces.
Keep the [C client test](ime-engine/tests/c_abi.c) as a check of the public C API.

- [Rust engine and public APIs](ime-engine/README.md)
- [Native layout and rendering](ime-engine/crates/ime-render/README.md)
- [Dictionary sources and regeneration](ime-engine/data/README.md)
- [Speech recognition](ime-engine/crates/ime-speech/README.md)
- [Development utilities](utils/README.md)

## Development and releases

Develop on `dev` and open a pull request from `dev` to `main`. Set `TZ=UTC`
in your shell before committing or merging. The required **Release checks**
job verifies the author and committer offsets of every incoming commit,
including merge commits. Both must be `+0000`.

GitHub creates merge commits on its own servers. Local `TZ` does not control
their timestamps. After the release PR passes, use the
[REST time zone header](https://docs.github.com/en/rest/using-the-rest-api/timezones-and-the-rest-api)
and pin the merge to the reviewed head.

```sh
gh api --method PUT -H 'Time-Zone: Etc/UTC' \
  "repos/{owner}/{repo}/pulls/$PR_NUMBER/merge" \
  -f merge_method=merge -f sha="$(git rev-parse HEAD)"
```

For each release, increase both fields in [android/version.properties](android/version.properties).
Use a three-part numeric version name and an Android version code higher than
all previously distributed builds. Run the same policy check locally after fetching `origin/main`.

```sh
python3 utils/ci_release.py check "$(git rev-parse origin/main)" "$(git rev-parse HEAD)"
```

The [Android workflow](.github/workflows/android.yml) runs Rust formatting,
input and layout tests, packaging, localization and downloader tests. Once the
version bump lands on `main`, it builds standalone ARM64 and x86-64 APKs on
separate runners. A fresh signing job uses the `android-release` environment.
It checks the existing public certificate fingerprint and verifies both packages.
Only then does GitHub publish `v<versionName>` with both installers,
`SHA256SUMS` and `release.json`. To retry a failed release, rerun its push
workflow. Running the workflow manually on `main` tests the build and signing
without publishing a tag or release.

The [download site](https://fumo-ime.pages.dev) links directly to the signed
GitHub release assets. Cloudflare Pages builds [the static site](download/README.md)
from `main`. Keep local signing material outside the checkout.
