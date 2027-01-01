# FUMO Keyboard downloads

[Download FUMO](https://fumo-ime.pages.dev/) or browse the
[GitHub releases](https://github.com/soirihiroka/fumo-ime/releases).

## Website and APKs

The Cloudflare Pages project `fumo-ime` uses the GitHub repository
`soirihiroka/fumo-ime`, production branch `main`, output directory
`download/site` and no build command. Only that directory is public.
Run `node --test download/app.test.mjs` to verify the installer links and
certificate fingerprint. The page works without JavaScript.

The [Android release workflow](../README.md#development-and-releases) builds,
signs and verifies both standalone installers. Keep the GitHub asset names
`fumo-keyboard-arm64-v8a.apk`, `fumo-keyboard-x86_64.apk`, `SHA256SUMS` and
`release.json` stable across tags. GitHub resolves the latest release links
when a visitor downloads a file. An APK release needs no Pages upload.
Use versioned release URLs when sharing a specific build.

Keep the existing release key and its password backed up outside the checkout.
Android requires the same signing certificate for updates. The public
fingerprint appears on the site and in the release manifest.

## Language packs

Installed keyboards use `https://fumoime.pages.dev/language-data/`. Keep this
separate Direct Upload project available. Its root points to the new site.
English, Hebrew, Arabic and Hindi are bundled. Other packs download on demand
and work offline once installed.

When language data changes, use Python 3.14+, Node.js 22+ and the authenticated
`cf` CLI. From the release checkout, download the signed release into an ignored
directory and prepare the language data.

```sh
gh release download vVERSION --dir dist/releases/VERSION
python3 utils/build_language_packs.py
python3 utils/release_android.py --release dist/releases/VERSION
```

The release tool validates the APK bytes, language catalog, compressed objects,
decompressed hashes and notices. The staged site excludes APKs. Preserve
older content-addressed objects for existing installations. Run the last
command with `--publish` to update the language host using the cf CLI. Keep
Cloudflare credentials in the CLI credential store.
