Use dependencies compatible with the MIT or Apache 2.0 license.

## Code organization

- Prefer portable Rust for input, prediction, ranking, learning and layout logic. Keep Android-specific APIs and lifecycle work in the host. Use the existing UniFFI boundary.
- Keep the maintained implementation, tests and required provenance in Git. Keep personal paths, device identifiers, local investigation notes and intermediate work out of tracked files. Use placeholders in examples.

## Keep the workspace clean

- Ignore the entire `tasks/performance/` directory. Nothing inside it belongs in Git, including reports, notes, JSON, XML, screenshots, logs, traces, and benchmark results. Do not add exceptions or force-add its contents.
- Before creating or downloading temporary files, build outputs, caches, diagnostic dumps, benchmark data, model research checkpoints, or other working artifacts, choose an ignored destination and add the appropriate `.gitignore` rule first if one is missing. Do this proactively, before artifacts accumulate or appear in the change list.
- Prefer existing ignored locations such as `android/build/`, `ime-engine/target/`, `models/`, `dist/`, or `/tmp/`. When new workspace clutter is discovered, add a scoped ignore rule immediately and remove already-tracked generated files from Git's index while preserving their local copies.
- Keep actual application source, required shipped runtime assets, build inputs, tests, licenses, and source provenance outside ignored working-output directories. Do not hide required source by ignoring broad extensions such as every `.json`, `.xml`, or `.bin` in the repository.
- Before every commit, inspect `git status --short --untracked-files=all` and verify generated artifacts are ignored with `git check-ignore`. Never use `git add -f` to bypass these rules.

## Device testing

- Prefer a user-approved physical device over an Android Virtual Device (AVD). If the physical device is unavailable, do not automatically fall back to an emulator. Ask the human and wait for explicit confirmation before creating any AVD. Approval to create an AVD does not authorize testing on it.
- Use only the single user-approved test device recorded in the ignored `.android-test-device.json`. All other devices and aliases are prohibited. If the file is missing or the target differs, do no device work until the user explicitly authorizes a target. Never infer authorization from attached devices or change the target without the user's approval.
- Identify the device with `adb devices -l` and verify its manufacturer/model before testing. Pin every command to its serial with `adb -s`; never rely on an implicit device when multiple phones may be connected.
- Coordinate exclusive device use across agents and sessions. Restore temporary settings and preferences after tests, and preserve existing learning, clipboard history, and other user data.
- Do not uninstall the main keyboard or clear its data as test setup/cleanup. Keep `android.injected.androidTest.leaveApksInstalledAfterRun=true`: AGP otherwise uninstalls the app after connected tests, removing its data. Prefer explicit install-with-replacement and `am instrument` for controlled live runs.
- Validate release reports with the opt-in, non-debuggable `releaseCheck` variant (`-PfumoReleaseCheck=true`) in its separate `.releasecheck` package. Debug-only device tests and matching native bytes do not establish first-install release behavior. Verify the QA APK's application ID and debuggable flag before installing it; never replace or wipe the user's main app to obtain a fresh install.

## Recognition behavior

- Keep the current model's original preprocessing. Do not add extra filters, language-specific filtering exceptions, forced words, or word-specific ranking rules to conceal model errors. Improve the model or fix a demonstrated general implementation bug instead.
- Regression targets belong in assertions, never as recognizer hints or expected-result inputs. Preserve existing personalization and deliberate user-authored remapping, with compatible score scales and tests using persisted history.
