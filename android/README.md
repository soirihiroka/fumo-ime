# FUMO Keyboard for Android

FUMO Keyboard uses one portable Rust input library for Latin, Japanese,
Chinese and Korean. The whole keyboard, panels and clipboard editor use Rust, Taffy and
GPU Skia. Settings use Kotlin and Jetpack Compose. Composition, conversion,
autocomplete, correction and learning also execute in Rust using permissively
licensed dictionary data. UniFFI generates the editor/platform contracts;
handwritten JNI transfers only Android Surface and MotionEvent ownership.

## Checkout and build

The build uses the checked-in portable dictionary data and does not require
upstream submodule checkouts:

```sh
cd android
./gradlew :app:assembleDebug
```

Debug builds compile and package one ABI, defaulting to `arm64-v8a`. To build for
`x86_64`, use `./gradlew :app:assembleDebug -PdebugAbi=x86_64`.
`debugAbi` also accepts `arm64-v8a` and can be set in your local Gradle properties.
Without that override, Android Studio's injected device ABI selects the target
when available. Each release installer targets one ABI.

Dictionary regeneration tools download individual AOSP files at pinned commits;
no upstream Git checkout is needed. See `../ime-engine/data/README.md`.

Gradle cross-compiles `ime-bindings` and `ime-render` and runs the pinned build-time generator
from `../utils/uniffi-bindgen`. Generated Kotlin and native libraries stay under
`ime-bridge/build/`; no generated source is checked in.

The debug APK is written to `app/build/outputs/apk/debug/app-debug.apk`.
Android SDK 37, NDK 30.0.16248370, JDK 17 or newer, Rust and `cargo-ndk` are
used by the build. Install `cargo-ndk` with `cargo install cargo-ndk --locked`,
and install the Rust target for your debug ABI (`aarch64-linux-android` or
`x86_64-linux-android`) with `rustup target add`; release builds need both.
The predictor's CPU runtime also requires Python 3 and CMake on the host.
Gradle builds it with the selected Android NDK; no model conversion runs during
an ordinary app build. Native code uses release optimization in debug APKs;
the APK remains debuggable. Gradle caches task outputs and unchanged UniFFI
bindings, and local input/speech crates use incremental release compilation.
On hosts with `flock`, the wrapper serializes simultaneous CLI builds to protect
shared APK/native outputs while retaining parallel tasks inside each build.

Prefer the [approved physical device](../utils/README.md) for live tests.
[Device testing rules](../AGENTS.md#device-testing) require explicit human
confirmation before creating any Android Virtual Device (AVD).
The optional tablet display test also requires `emulateTabletDisplay=true` and
the matching `authorizedManufacturer` and `authorizedModel` instrumentation arguments.

To measure the debug IME, build both test APKs and run the independent input
driver from the repository root

```sh
./android/gradlew -p android :app:assembleDebug :app:assembleDebugAndroidTest :keyboard-benchmark:assembleDebugAndroidTest
python3 utils/benchmark_android.py --device YOUR_ADB_SERIAL --apk android/app/build/outputs/apk/debug/app-debug.apk --effect BOUNCE
```

The driver verifies the APK is debuggable, injects 96 edits at ten keys per
second, and checks every intermediate editor value. The IME, native editor and
driver use separate processes. Previews, suggestions, correction, learning,
swipe typing and vibration stay enabled. Other effects and sentence-capitalized
fields are available through `--effect` and `--capitalization SENTENCES`.
The utility restores preferences and the selected keyboard, including on test
failure, and writes APK metadata, timestamps and Android frame statistics under
`android/build/reports/performance/`. An alternative enabled IME is required.
Use `utils/profile_android_keyboard.py --device YOUR_ADB_SERIAL --effect BOUNCE
--output android/build/reports/rust-surface/profile` for Perfetto and actual EGL
presentation timestamps. Ordinary ViewRoot `gfxinfo` does not measure the native
SurfaceView buffers. The profile utility restores its timestamp property and the
driver restores keyboard preferences/selection. See
`../ime-engine/crates/ime-render/README.md` for the current architecture. Local benchmark output belongs in ignored `../tasks/performance/`.

The Gradle wrapper downloads the pinned Gradle distribution.
The app requires Android 14 (API 34), which supplies the API for keeping enabled
language/layout profiles synchronized with Android's system keyboard picker.

## Modules

- `keyboard-core`: Android editor and platform-action contracts.
- `ime-bridge`: Android editor/UTF-16 adaptation, SurfaceView lifecycle, raw event
  ownership, accessibility and opaque Android inline-autofill surfaces. Generated
  UniFFI calls connect to the Rust workspace; no keyboard geometry or drawing
  commands pass through Kotlin.
- `keyboard-benchmark`: independent real-touch typing driver.
- `app`: input service, spell checker, preferences, platform clipboard/recording
  adapters, and Compose settings.
- `../ime-engine/crates/ime-render`: native Skia/EGL, Taffy scene, animation,
  gesture routing, panels and shared native text document.

The live keyboard and settings previews use the same Rust layouts and painter.
Engine candidates and adaptive hit priors go directly between Rust engine and
renderer. One shared backend owns dictionaries; the renderer does not embed a
second copy. See the [renderer architecture](../ime-engine/crates/ime-render/README.md).

## Source and licensing

The AOSP-derived source/data retain their Android Open Source Project and OMRON
copyright notices and Apache License 2.0 terms.
LatinIME's bundled dictionaries remain in
`../ime-engine/data/latin/`, with provenance in `../ime-engine/data/README.md`
and notices in `../ime-engine/licenses/LatinIME-NOTICE`. Notices for the other
portable dictionaries also remain in `../ime-engine/licenses/`. PinyinIME's
converted dictionary remains in `../ime-engine/data/pinyin.msgpack`; the data
README describes regeneration from pinned source downloads for all languages.

## Keyboard tools

The toolbar provides clipboard history, stickers, a Bitwarden shortcut and voice
typing; Settings is in expanded tools. Clipboard history persists until manually
deleted, without automatic expiry or count limits. Private editors and clipboard
items marked sensitive are excluded. Cards support paste, pin, edit and deletion.

Voice typing requests microphone permission and sends PCM audio to Rust for
incremental transcription. Users choose a speech model downloaded into the local
cache; models are not bundled. Keys remain visible during dictation. Audio is not
saved as recording files, and there is no recording library or translation tool.

English QWERTY and Japanese QWERTY are enabled by default. Add keyboard exposes
Spanish, French, German, Italian, both Portuguese variants, Russian, Czech,
Danish, Greek, Finnish, Croatian, Lithuanian, Latvian, Norwegian, Dutch, Polish,
Romanian, Slovenian, Serbian, Swedish and Turkish with actual offline dictionaries
and locale layouts/accents. Japanese offers romaji, Gojuon, 12-key kana, Godan
and JIS kana. Chinese offers Pinyin, Pinyin9, Zhuyin, Zhuyin9, Xiaohe Shuangpin,
Cangjie, Quick, Wubi and five-stroke. Q9 works with an explicitly imported
compatible user table; no proprietary vendor Q9 code table is bundled.

Tablets use native compact/tablet/large layouts and split geometry. The dedicated
apostrophe is retained. Material 3 is pinned for settings; the keyboard uses
cached Rust Skia paths and shaped paragraphs. The Bitwarden shortcut retains its
original shield, and Android supplies the password-manager suggestion surfaces.

## Offline context prediction

The optional RWKV7 g1d 0.1B Q5_1 model supports local next-token hints. Install the app, then run from the repository root:

```sh
python3 utils/setup_prediction.py --device YOUR_ADB_SERIAL
```

The script verifies pinned SHA-256 checksums, downloads Apache-2.0 weights and
the tokenizer, and converts/quantizes them using the vendored MIT rwkv.cpp
runtime. First-time conversion needs `uv` and downloads CPU PyTorch. The
quantized model occupies about 264 MiB on the phone, outside the APK, in private
no-backup storage. The Rust predictor owns byte tokenization, the recurrent
state, model evaluation and hint ranking. Android schedules inference on a
separate worker after typing pauses and signals cancellation between tokens.
Hints supplement the existing dictionary predictions. Password, private, URL,
email and no-suggestions fields exclude context inference.
Runtime/model provenance and licenses are in `ime-bridge/src/main/cpp/rwkv/`
and `../ime-engine/licenses/`.

## Speech execution

Automatic speech execution prefers the official Moonshine Voice 0.1.6 ONNX
Runtime CPU INT8 path when its verified model files are installed. Existing
Burn CPU FP32, Vulkan and Hexagon choices remain available explicitly. Each
model card offers missing fast ONNX files or FP32 weights independently, so an
existing installation can upgrade without losing its precision choices. All
recognition remains local. Downloads include checksums and retain upstream
licenses.

## Launcher artwork

The Cirno fumo source SVG is kept in `docs/artwork/cirno_fumo_reference_rebuild.svg`.
Its paths and strokes are converted to native VectorDrawable
XML in `app/src/main/res/drawable/ic_launcher_foreground.xml`, with a dynamic accent
hair-color background and a separate monochrome drawable for themed icons. Both
launcher entries use these adaptive layers. The 108 dp layers use a 360-unit
viewport and translate the source by (57, 73), keeping the eyes and smile inside
the central safe area while allowing the face and hair to extend into the mask.
Legacy template bitmaps are omitted because the app requires API 34.

Flat hair and eye fills reference the Android system accent palette through
`res/values/launcher_colors.xml`, so the full-color icon follows the user’s wallpaper
colors without requiring an Activity theme. Outlines are black, with no gradients.
Face and eye highlights retain their
original colors. When themed icons are enabled, the launcher instead tints the
monochrome hair, eyes and linework using its own theme colors. Launcher icon caching
may delay refresh after a palette change.

## Hit-test debugging

Enable **Settings → Testing & debugging → Show hit-test borders** to outline the actual
touch regions. Likely next letters get larger invisible touch areas by moving
shared borders with neighboring letters. A lightweight dictionary-trained character
trigram supplies next-key probabilities for English, Japanese and Chinese input.
Each border uses a smoothed likelihood contrast between its two neighbors and
stays inside the padding between their painted keycaps. Tiny uncertain priors have
little influence, and the entire visible keycap always remains its own target.
Visible keycaps and labels stay fixed. Function keys, blank spacer/split gaps and row-spanning
keys are unchanged. Regions never overlap and stay frozen while fingers are down.
The latest queued prediction takes effect immediately after the final lift, so it
cannot reinterpret the active tap. The setting is saved and is off by default.

The key grid paints directly into a Rust-owned EGL/GLES Skia surface on the
native Choreographer frame thread. Cached key pictures and shaped paragraphs
serve drawing; Taffy geometry serves pixels, pointer routing and accessibility.
Springs follow Android's analytic equations. Swipe trails are smoothed tapered
GPU meshes with feathered vertex alpha, requiring no bitmap or blur layer.
Popups, effects, panels and candidate animations remain native. The manifest
sets `android:hardwareAccelerated="true"`; the keyboard uses its own GPU pipeline.

Run `python3 utils/audit_surface_lifecycle.py --device YOUR_ADB_SERIAL` after
building/installing the app and test APK to exercise hide/reopen, Home, screen
wake and rotation against the synthetic editor. It verifies the real surface,
visibility and first-buffer acknowledgments and restores changed settings.

## Publish a downloadable release

For release startup and crash checks, build an isolated, non-debuggable QA app:

```sh
cd android
./gradlew :app:assembleReleaseCheck :app:assembleReleaseCheckAndroidTest -PfumoReleaseCheck=true -PfumoReleaseAbi=arm64-v8a
```

This uses the release configuration in a separate `.releasecheck` application,
signed with the development key for instrumentation. The shipping release has
no QA fixtures. Check the package ID and debuggable flag, install with replacement,
and run its `.releasecheck.test` instrumentation. Preserve the user's main app
and its data. Exercise a fresh language store, preview rendering, and renderer
recovery in addition to the normal debug tests.

Cold-start testing must also launch the IME normally, without instrumentation
initializing the target process first. For a user-approved device, keep the exact
`serial`, `manufacturer` and `model` in the ignored repository-root JSON file
`.android-test-device.json`. Use a single object with three string fields.
Do not commit device details or diagnostic captures. After building both QA
APKs, return to the repository root and run

```sh
python3 utils/audit_release_startup.py --device YOUR_ADB_SERIAL --fresh --cold-starts 6 --cycles 100
```

This acquires the shared device lock, verifies the configured target and non-debuggable QA
package, and optionally removes **only** `.releasecheck` for a fresh installation.
It exercises an external synthetic editor, verifies presented native key pixels
and process continuity, and records memory snapshots across reopen, Home, wake
and rotation. IME selection, screen timeout and rotation settings are restored in
`finally`. Reports remain under ignored `android/build/reports/release-startup/`;
`--output` may select another ignored location. Pillow is required by the host
Python used to inspect screenshots. The main keyboard is never cleared or replaced.

To reproduce a post-update crash, run without accessibility
automation and replace the selected QA keyboard while it is bound:

```sh
python3 utils/audit_release_startup.py --device YOUR_ADB_SERIAL --fresh --cold-starts 0 --updates 3 --cycles 20 --skip-sleep --require-accessibility-off
```

The target must be unlocked. `--skip-sleep` preserves that state on PIN-protected
devices. Reopen checks return focus to the synthetic editor before requesting
the keyboard, since Back can also navigate away from the activity. The utility verifies its manufacturer/model, uses
its own shared device lock, and preserves accessibility settings. Package
replacement intentionally restarts the QA process; each update must produce a
usable keyboard before normal lifecycle checks begin.

Run `NativeAccessibilityDisabledInstrumentedTest` separately from tests that
acquire ordinary `UiAutomation`: that connection enables accessibility and masks
the crash. The regression verifies accessibility is actually off, attaches a
real native keyboard, dispatches configuration changes, and checks continued
presentation. `sendAccessibilityEventUnchecked` requires an enabled check at
the central content-change helper, including the configuration-change caller.

The sustained-use regression also exercises 40 rounds of real taps, swipes,
Japanese conversion, private emoji queries and hide/show in one process with
personalization enabled. It checks that file descriptors do not accumulate.
Language packs are installed before this test to keep data download availability
separate from lifecycle and state-retention failures.

`NativeStartupRecoveryInstrumentedTest` separately injects constructor failure,
persistent startup failure, failed native-window acquisition, interrupted
hide/show recovery, stale redraw acknowledgment, held-delete retirement and
hidden state updates. It
verifies real native pixels after recovery. These are controlled error-path
regressions, not claims of a spontaneous graphics-driver crash. Credential-
protected media is not accessed before first unlock; it remains in credential-
protected storage as described by [Android Direct Boot](https://developer.android.com/privacy-and-security/direct-boot).

In portrait, the emoji tray adds up to 124 dp at the default keyboard scale.
Landscape browsing keeps the regular keyboard height. Search is
measured separately from browsing and retains its private native query field.

The **Testing & debugging → Share keyboard diagnostics** action exports local
failure classes/stack frames, app/device versions, and abnormal Android process
exit metadata. It excludes exception messages, typed text, clipboard entries and
dictionaries. Nothing is uploaded automatically. The bounded log survives a
process restart, and uncaught failures still reach Android's normal crash handler.
Use this report from an affected phone when the spontaneous trigger cannot be
reproduced on the QA device; controlled error injection alone does not establish
that trigger.

Generate selected-language data with `python3 utils/build_language_packs.py`, then
build signed standalone ARM64 and x86-64 installers with
`python3 utils/release_android.py --version 1.1.1` from the repository root. ARM64
is the website default; each APK installs independently. Add `--publish` only
after validation to upload manually to static Cloudflare Pages. See
[download publishing](../download/README.md) for signing-key backups,
prerequisites, downloaded language packs, and reusing a built release. No
automatic deployment is configured.
