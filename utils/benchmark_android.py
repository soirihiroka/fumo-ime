"""Measure the installed debuggable IME from an independent Android process.

Build app + both test APKs first. This script backs up and restores keyboard
preferences and the selected IME, including when a test fails. Models are kept.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shlex
import subprocess
import uuid
import zipfile
from pathlib import Path

from android_tools import app_path_exists, device_session, report_path

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = "org.furrysoftwarefoundation.fumokeyboard"
DRIVER = PACKAGE + ".benchmark.test"
PREFERENCES = "files/datastore/keyboard_preferences.preferences_pb"


def benchmark_profile(locale: str, require_ascii: bool = True) -> tuple[str, str]:
    """Resolve the real catalog default, and require physical ASCII letter keys."""
    if not re.fullmatch(r"[A-Za-z]{2,3}[-_][A-Za-z]{2}", locale):
        raise ValueError(
            "locale must be a supported language-region tag, for example lv-LV"
        )
    language, region = locale.replace("_", "-").split("-")
    canonical = language.lower() + "_" + region.upper()
    catalog = (
        ROOT
        / "android/app/src/main/java/org/furrysoftwarefoundation/fumokeyboard/data/EnabledKeyboard.kt"
    ).read_text()
    profiles = re.findall(
        r'EnabledKeyboard\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)', catalog
    )
    profile = next(
        ((tag, layout) for tag, layout in profiles if tag == canonical), None
    )
    if profile is None:
        raise ValueError("locale has no supported keyboard profile: " + locale)
    if require_ascii and (
        profile[1] not in {"qwerty", "azerty", "qwertz", "dvorak"}
        or language.lower() in {"ru", "el", "sr", "ja", "zh", "ko"}
    ):
        raise ValueError(
            "this driver's literal Latin-output assertions do not support the catalog default for: "
            + locale
        )
    return canonical.replace("_", "-"), profile[0] + ":" + profile[1]


def benchmark_swipe_word(word: str) -> str:
    if not re.fullmatch(r"[A-Za-z]{2,48}", word):
        raise ValueError("swipe-word must contain 2–48 ASCII letters")
    return word.lower()


def parse_args(description: str = __doc__, *, require_output: bool = False):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--device", required=True)
    parser.add_argument(
        "--apk", type=Path, help="Optional APK to install before measurement"
    )
    parser.add_argument(
        "--setup-apk",
        type=Path,
        help="APK matching the app test resources, when measuring a differently optimized or older APK",
    )
    parser.add_argument(
        "--workload",
        choices=("TYPING", "SWIPE_ONE", "SWIPE_TWO", "STARTUP"),
        default="TYPING",
    )
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument(
        "--locale",
        default="en-US",
        help="Supported catalog locale with ASCII physical letter keys (default: en-US)",
    )
    parser.add_argument(
        "--swipe-word",
        default="keyboard",
        help="ASCII word for the first swipe pointer (default: keyboard)",
    )
    parser.add_argument(
        "--effect",
        choices=("NONE", "HIGHLIGHT", "BOUNCE", "RIPPLE", "GLOW", "SPARKLE"),
        default="BOUNCE",
    )
    parser.add_argument(
        "--capitalization", choices=("NONE", "SENTENCES"), default="NONE"
    )
    parser.add_argument("--features", choices=("FULL", "DETERMINISTIC"), default="FULL")
    parser.add_argument(
        "--output",
        type=report_path,
        required=require_output,
        default=ROOT / "android/build/reports/performance",
    )
    args = parser.parse_args()
    try:
        args.locale, profile_id = benchmark_profile(
            args.locale, require_ascii=args.workload != "STARTUP"
        )
        args.swipe_word = benchmark_swipe_word(args.swipe_word)
    except ValueError as error:
        parser.error(str(error))
    if args.rounds < 1:
        parser.error("rounds must be positive")
    return args, profile_id


def main() -> None:
    args, profile_id = parse_args()
    with device_session(args.device) as adb:
        run_benchmark(args, profile_id, adb)


def run_benchmark(args: argparse.Namespace, profile_id: str, adb: list[str]) -> None:
    args.output.mkdir(parents=True, exist_ok=True)

    def command(*parts: str, check: bool = True) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            adb + list(parts),
            check=check,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )

    def shell(*parts: str, check: bool = True) -> str:
        return command("shell", shlex.join(parts), check=check).stdout.strip()

    def digest(path: Path) -> str:
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()

    def install(path: Path, package: str) -> None:
        installed = shell("pm", "path", package, check=False)
        if installed.startswith("package:"):
            device_path = installed.splitlines()[0].removeprefix("package:")
            installed_hash = shell("sha256sum", device_path, check=False).split()
            if installed_hash and installed_hash[0] == digest(path):
                return
        with zipfile.ZipFile(path) as archive:
            bad_entry = archive.testzip()
            if bad_entry is not None:
                raise RuntimeError(
                    "APK integrity failed before installation: " + bad_entry
                )
        output = command("install", "-r", "-t", str(path)).stdout
        if "Success" not in output:
            raise RuntimeError(output)

    original_awake = shell("settings", "get", "global", "stay_on_while_plugged_in")
    previous_ime = shell("settings", "get", "secure", "default_input_method")
    original_settings = {
        key: shell("settings", "get", "secure", key)
        for key in (
            "enabled_input_methods",
            "selected_input_method_subtype",
            "input_methods_subtype_history",
        )
    }
    methods = shell("ime", "list", "-s").splitlines()
    fallback = next(
        (method for method in methods if not method.startswith(PACKAGE + "/")), None
    )
    if not fallback:
        raise RuntimeError(
            "An alternative enabled IME is required to safely restore preferences"
        )
    android_user = shell("am", "get-current-user").strip()
    if not android_user.isdigit():
        raise RuntimeError(
            "Cannot identify Android user for preference/learning-store backup"
        )
    # Snapshot both storage contexts: AndroidX's Context DataStore delegate may
    # resolve applicationContext to credential storage even when called through
    # a device-protected wrapper. This also preserves future migration leftovers.
    preference_paths = [
        f"/data/user/{android_user}/{PACKAGE}/" + PREFERENCES,
        f"/data/user_de/{android_user}/{PACKAGE}/" + PREFERENCES,
    ]
    backup = "cache/external-benchmark-" + uuid.uuid4().hex + ".pb"
    preference_snapshots = []
    # Full-feature swipes may update personal dictionaries/gesture trajectories.
    # Snapshot both Android storage contexts while the IME is stopped, then
    # restore byte-for-byte; model weights live elsewhere and are never copied.
    store_snapshots = []
    try:
        shell("svc", "power", "stayon", "true")
        shell("ime", "set", fallback)
        shell("am", "force-stop", PACKAGE)
        for index, path in enumerate(preference_paths):
            present = app_path_exists(shell, PACKAGE, path)
            saved = backup + f"-preferences-{index}"
            original_hash = None
            if present:
                original_hash = shell("run-as", PACKAGE, "sha256sum", path).split()[0]
                shell("run-as", PACKAGE, "cp", path, saved)
            preference_snapshots.append((path, saved, present, original_hash))
        for index, store in enumerate(
            (
                f"/data/user_de/{android_user}/{PACKAGE}/no_backup/rust-ime",
                "no_backup/rust-ime",
            )
        ):
            present = app_path_exists(shell, PACKAGE, store, directory=True)
            saved = backup + f"-store-{index}"
            if present:
                shell("run-as", PACKAGE, "cp", "-a", store, saved)
            store_snapshots.append((store, saved, present))
        setup_apk = args.setup_apk or args.apk
        if setup_apk:
            install(setup_apk.resolve(), PACKAGE)
        install(
            ROOT
            / "android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk",
            PACKAGE + ".test",
        )
        install(
            ROOT
            / "android/keyboard-benchmark/build/outputs/apk/androidTest/debug/keyboard-benchmark-debug-androidTest.apk",
            DRIVER,
        )
        setup = shell(
            "am",
            "instrument",
            "-w",
            "-r",
            "-e",
            "configureExternalBenchmark",
            "true",
            "-e",
            "effect",
            args.effect,
            "-e",
            "preview",
            "true",
            "-e",
            "features",
            args.features,
            "-e",
            "locale",
            args.locale,
            "-e",
            "swipeWord",
            args.swipe_word,
            "-e",
            "startupBenchmark",
            str(args.workload == "STARTUP").lower(),
            "-e",
            "class",
            PACKAGE + ".KeyboardBenchmarkSetupTest",
            PACKAGE + ".test/androidx.test.runner.AndroidJUnitRunner",
        )
        (args.output / "setup.txt").write_text(setup + "\n")
        if "OK (1 test)" not in setup:
            raise RuntimeError("Benchmark setup failed; see setup.txt")
        if args.apk and args.setup_apk:
            install(args.apk.resolve(), PACKAGE)
        shell("input", "keyevent", "KEYCODE_WAKEUP")
        shell("wm", "dismiss-keyguard", check=False)
        result = shell(
            "am",
            "instrument",
            "--no-hidden-api-checks",
            "-w",
            "-r",
            "-e",
            "externalBenchmark",
            "true",
            "-e",
            "rounds",
            str(args.rounds),
            "-e",
            "capitalization",
            args.capitalization,
            "-e",
            "locale",
            args.locale,
            "-e",
            "swipeWord",
            args.swipe_word,
            "-e",
            "profileId",
            profile_id,
            "-e",
            "swipePointers",
            "2" if args.workload == "SWIPE_TWO" else "1",
            "-e",
            "class",
            PACKAGE
            + ".benchmark."
            + (
                "ExternalStartupLatencyTest#controlledStartupCohorts"
                if args.workload == "STARTUP"
                else "ExternalTypingLatencyTest#"
                + (
                    "sustainedTypingFromIndependentProcess"
                    if args.workload == "TYPING"
                    else "continuousNativeSwipes"
                )
            ),
            DRIVER + "/androidx.test.runner.AndroidJUnitRunner",
        )
        (args.output / "test.txt").write_text(result + "\n")
        for source, name in (
            [
                ("external-startup-performance.txt", "frames.txt"),
                ("external-startup-samples.csv", "samples.csv"),
                ("external-startup-events.jsonl", "startup-events.jsonl"),
            ]
            if args.workload == "STARTUP"
            else [
                ("external-input-performance.txt", "frames.txt"),
                ("external-input-samples.csv", "samples.csv"),
            ]
        ):
            output = command(
                "shell", "run-as", DRIVER, "cat", "cache/" + source, check=False
            )
            if output.returncode == 0:
                (args.output / name).write_text(output.stdout)
        installed_apk = (
            shell("pm", "path", PACKAGE).splitlines()[0].removeprefix("package:")
        )
        installed_digest = shell("sha256sum", installed_apk).split()[0]
        metadata = {
            "android": shell("getprop", "ro.build.version.release"),
            "effect": args.effect,
            "preview": True,
            "capitalization": args.capitalization,
            "rounds": args.rounds,
            "keysPerSecond": 10 if args.workload == "TYPING" else None,
            "workload": args.workload,
            "locale": args.locale,
            "keyboardProfile": profile_id,
            "preferenceBackups": [
                {"path": path, "existed": present, "sha256": digest}
                for path, _, present, digest in preference_snapshots
            ],
            "swipeWord": args.swipe_word,
            "features": args.features,
            "apkSha256": installed_digest,
            "debuggable": "DEBUGGABLE" in shell("dumpsys", "package", PACKAGE),
        }
        (args.output / "metadata.json").write_text(
            json.dumps(metadata, indent=2) + "\n"
        )
        if "OK (1 test)" not in result:
            raise RuntimeError("Benchmark failed; see test.txt and frames.txt")
        print(
            (args.output / "frames.txt")
            .read_text()
            .split("Applications Graphics")[0]
            .strip()
        )
    finally:
        shell("settings", "put", "global", "stay_on_while_plugged_in", original_awake)
        shell("ime", "set", fallback)
        shell("am", "force-stop", PACKAGE)
        for store, saved, present in store_snapshots:
            # Retain the experiment's files until restoration verifies, so a
            # failed copy does not destroy either version of the learning store.
            changed = store + ".benchmark-experiment-" + backup.rsplit("/", 1)[-1]
            current = app_path_exists(shell, PACKAGE, store, directory=True)
            if current:
                shell("run-as", PACKAGE, "mv", store, changed)
            if present:
                shell("run-as", PACKAGE, "cp", "-a", saved, store)
                check = command(
                    "shell", "run-as", PACKAGE, "diff", "-qr", saved, store, check=False
                )
                if check.returncode != 0:
                    raise RuntimeError(
                        "Learning-store restoration mismatch; backups retained at "
                        + saved
                    )
            shell("run-as", PACKAGE, "rm", "-rf", saved, changed)
        for path, saved, present, original_hash in preference_snapshots:
            if present:
                shell("run-as", PACKAGE, "cp", saved, path)
                restored_hash = shell("run-as", PACKAGE, "sha256sum", path).split()[0]
                if restored_hash != original_hash:
                    raise RuntimeError(
                        "Preference restoration checksum mismatch; backup retained at "
                        + saved
                    )
                shell("run-as", PACKAGE, "rm", saved)
            else:
                shell("run-as", PACKAGE, "rm", "-f", path)
        enabled = original_settings["enabled_input_methods"]
        if enabled != "null":
            shell("settings", "put", "secure", "enabled_input_methods", enabled)
        if previous_ime and previous_ime != "null":
            shell("ime", "set", previous_ime)
        for key in ("selected_input_method_subtype", "input_methods_subtype_history"):
            value = original_settings[key]
            if value == "null":
                shell("settings", "delete", "secure", key)
            else:
                shell("settings", "put", "secure", key, value)


if __name__ == "__main__":
    main()
