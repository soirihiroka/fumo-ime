# Fumo Keyboard downloads

Public site: https://fumoime.pages.dev

The [GitHub release workflow](../README.md#development-and-releases) publishes signed installers on GitHub. Cloudflare Pages deployment is separate and manual.

## Build and publish

From the repository root:

```sh
python3 utils/build_language_packs.py
python3 utils/release_android.py --version 1.1.1 --publish
```

To choose a version name:

```sh
python3 utils/release_android.py --version 1.1.1 --publish
```

Without `--publish`, the command only builds and prepares local files. To upload
an already built release without recompiling:

```sh
python3 utils/release_android.py --release dist/releases/VERSION_CODE --publish
```

The command builds two **standalone** installers serially with
`:app:assembleRelease -PfumoReleaseAbi=arm64-v8a` and `x86_64`. Both use the same
version code and persistent signing certificate. No universal APK is the default;
plain `assembleRelease` builds ARM64. Each installer contains exactly its own ABI
and can be installed by opening that one APK. This is not an Android split-APK
set requiring a special installer. The website defaults to ARM64 and offers an
explicit x86-64 choice.

Every APK passes full ZIP/CRC/abandoned-space, required-file, exact native-output,
license, catalog, QNN-asset, signature, package/version and minimum-SDK validation.
The ELF audit requires exactly one `OrtGetApiBase` exporter per ABI and verifies
Moonshine/JNI link that same full ONNX Runtime. Gesture inference also loads that
one runtime. Unused QNN DSP/GPU backends are excluded; all supported HTP
skeletons/stubs, Prepare and System libraries remain. Direct-download APKs
compress native libraries; Android extracts them once during installation and
subsequently loads ordinary memory-mapped files. Opening the keyboard does not
decompress libraries. Model bytes and recognition preprocessing remain unchanged.

Version codes increase automatically. Outputs are under ignored `dist/releases/`
and `dist/pages/`. `release.json` schema 2 lists both `artifacts` with individual
ABI, filename, size and SHA-256; `defaultAbi` is `arm64-v8a`. Optional speech and
additional neural models retain their existing separate model setup.

Prerequisites are the Android/Rust build tools described in
[the Android README](../android/README.md), Python 3.14+, Node.js 22+, and an
authenticated Cloudflare `cf` CLI (`cf auth login`). Tested with cf
`1.0.0-beta.28`. Cloudflare credentials stay in its normal CLI credential store;
the upload helper resolves them in memory and never writes or prints tokens.

## Signing and updates

On the first build, a persistent signing key is created in:

```text
~/.config/fumo-keyboard/release.p12
~/.config/fumo-keyboard/signing.json
```

`XDG_CONFIG_HOME` overrides `~/.config`. Both files have owner-only permissions.
Back up both files securely: the same key is needed to sign future app updates.
The website and public release metadata contain only the public certificate
fingerprint, never the key or its password. Production signing is separate from
Android's debug signing; a locally installed debug APK cannot be replaced in
place by this release signature.

## Fully static Pages hosting

Pages has a [25 MiB limit per static asset](https://developers.cloudflare.com/pages/platform/limits/#file-size).
The builder splits each signed ABI APK into 20 MiB static assets under an ABI-specific path. Browser JavaScript
fetches and verifies each part with Web Crypto, then combines their Blobs into
one normal `.apk` download. Users do not have to join files themselves. APK parts
are processed individually rather than allocating a full-APK JavaScript buffer.
The page shows progress and supports cancellation. JavaScript must be enabled,
and the tab needs to remain open while the download is prepared.

This uses only the free static Cloudflare Pages hosting product: no Pages
Functions, Workers, R2 buckets, databases, Git build integration or deployment
hooks. Large downloads are assembled on the visitor's device, not on a server.

The upload helper uses the same BLAKE3 hashing and Pages asset-upload API as
Cloudflare's tooling. The final static deployment is created with
`cf pages deployments create`, without a worker bundle. The small
`pages_assets.mjs` adapter is necessary because the tested cf version does not
expose Pages asset-upload subcommands; it uses that installed CLI's
authentication resolver. A future cf upgrade that changes those internal exports
may require updating the adapter.

The current page is at the project URL; each upload also prints an immutable
Pages deployment URL. Keep the local release output if you want to republish an
older build. Deployment receipts are saved alongside the prepared site.

## Check the static downloader

```sh
node --test download/app.test.mjs
```

The checks cover exact APK assembly, progress, SHA-256 verification, truncation,
HTTP errors, cancellation and same-origin-only part paths. After publishing,
verify `/release.json`, `/SHA256SUMS`, and download the static parts through the
same client assembler. The resulting public APK should match the release SHA-256
and pass `apksigner verify`.

The in-app browser host was unavailable during setup; HTTP and actual APK-byte
verification are used in addition to the downloader tests.

## Language data

The app bundles the tracked `ime-engine/data/language-packs/catalog.json`
as `assets/catalog.json`, plus verified compressed Hebrew, Arabic and Hindi
dictionary/key-model objects for offline first use. These shipped objects use a
`.pack` suffix so Android preserves the compressed bytes and their filenames.
Original dictionary/corpus/key-model bytes are generated
into ignored `dist/language-data/v1/<original-sha256>.gz` by
`utils/build_language_packs.py`; the common swipe network stays in the app. The
release tool validates both gzip transport hashes/sizes and decompressed original
hashes/sizes before publication, deduplicates identical objects, and publishes the
catalog at `/language-data/catalog.json` plus all original notices at
`/language-data/licenses/`. A custom generated directory may be passed with
`--language-packs PATH`.

Only enabled language packs are downloaded, then verified and stored locally for
fully offline use. The APK's UI translations and layout choices remain available.
Initial activation of other languages needs a network connection; Hebrew,
Arabic, Hindi and already installed packs do not. No server-side inference,
storage service or paid service is introduced.

For a data-only deployment preserving an older public APK/page, create a separate
hardlinked copy of its prepared static directory, then call
`release_android.stage_language_data(new_site, Path("dist/language-data"))`.
This validates and atomically replaces pack/catalog/notice entries, so old linked
files are never mutated. Keep the old `release.json` and all APK parts unchanged
until the newer standalone installers have been tested. Never publish a site
missing any catalog-referenced object.
