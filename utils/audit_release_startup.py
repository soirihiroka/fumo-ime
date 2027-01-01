#!/usr/bin/env python3
"""Audit non-debuggable keyboard cold starts without warming it in instrumentation.

Uses the isolated releaseCheck package and its external synthetic editor. --fresh
removes only QA data, never the main keyboard. Every device call is pinned and
locked; original IME, timeout and rotation settings are restored even on failure.
Screenshots, crash logs, process continuity and memory snapshots stay ignored.
Run with Python 3 and Pillow, after assembling releaseCheck and its test APK.
"""

import argparse
import json
import re
import shlex
import signal
import subprocess
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path

from android_tools import build_tool, device_session, report_path
from audit_surface_lifecycle import inspect_surface_pixels


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--device", required=True)
    parser.add_argument(
        "--fresh",
        action="store_true",
        help="Delete only isolated releaseCheck QA app data by reinstalling it",
    )
    parser.add_argument("--cycles", type=int, default=60)
    parser.add_argument("--cold-starts", type=int, default=4)
    parser.add_argument(
        "--skip-sleep",
        action="store_true",
        help="Keep a PIN-protected device unlocked; exercise reopen, Home and rotation only",
    )
    parser.add_argument(
        "--updates",
        type=int,
        default=0,
        help="Replace the bound QA IME in place and verify its first show",
    )
    parser.add_argument(
        "--require-accessibility-off",
        action="store_true",
        help="Fail if accessibility is enabled; never change accessibility settings",
    )
    parser.add_argument("--output", type=report_path)
    args = parser.parse_args()
    if min(args.cycles, args.cold_starts, args.updates) < 0:
        parser.error("Cycle counts must be nonnegative")
    root = Path(__file__).resolve().parents[1]
    out = (
        args.output
        or root
        / "android/build/reports/release-startup"
        / datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
    ).resolve()
    out.mkdir(parents=True, exist_ok=True)
    package = "org.furrysoftwarefoundation.fumokeyboard.releasecheck"
    test = package + ".test"
    apk = root / "android/app/build/outputs/apk/releaseCheck/app-releaseCheck.apk"
    test_apk = (
        root
        / "android/app/build/outputs/apk/androidTest/releaseCheck/app-releaseCheck-androidTest.apk"
    )
    aapt = build_tool("aapt2")
    verify_apk(aapt, apk, package, release=True)
    verify_apk(aapt, test_apk, test, release=False)
    with device_session(args.device) as prefix:
        run_audit(args, out, prefix, package, test, apk, test_apk)


def verify_apk(aapt, apk, package, *, release):
    badging = subprocess.check_output([aapt, "dump", "badging", apk], text=True)
    if not badging.startswith(f"package: name='{package}'"):
        raise RuntimeError("Unexpected QA package ID")
    if release and (
        "application-debuggable" in badging or "native-code: 'arm64-v8a'" not in badging
    ):
        raise RuntimeError("Expected a non-debuggable ARM64 releaseCheck QA APK")


def run_audit(args, out, prefix, package, test, apk, test_apk):
    ime = (
        package + "/org.furrysoftwarefoundation.fumokeyboard.ime.FumoInputMethodService"
    )
    component = test + "/org.furrysoftwarefoundation.fumokeyboard.PerfEditorActivity"
    channel = "cold-" + uuid.uuid4().hex

    def adb(*args, check=True, binary=False):
        r = subprocess.run(
            [*prefix, *map(str, args)],
            capture_output=True,
            text=not binary,
            timeout=40,
        )
        if check and r.returncode:
            raise RuntimeError(str(args) + ": " + str(r.stderr))
        return r.stdout

    def sh(*args, check=True):
        return adb("shell", shlex.join(map(str, args)), check=check).strip()

    def stopped(*_):
        raise SystemExit(143)

    signal.signal(signal.SIGTERM, stopped)
    rows = []
    saved = {}
    since = None

    def check_accessibility():
        if (
            args.require_accessibility_off
            and sh("settings", "get", "secure", "accessibility_enabled") != "0"
        ):
            raise RuntimeError(
                "Accessibility must be off for this regression; preserve user settings"
            )

    check_accessibility()
    other = next(
        (
            method
            for method in sh("ime", "list", "-s").splitlines()
            if method and not method.startswith(package + "/")
        ),
        None,
    )
    if not other:
        raise RuntimeError("An alternative enabled IME is required for cold starts")
    for key in [
        "default_input_method",
        "selected_input_method_subtype",
        "input_methods_subtype_history",
        "enabled_input_methods",
        "show_ime_with_hard_keyboard",
    ]:
        saved[("secure", key)] = sh("settings", "get", "secure", key)
    saved[("system", "screen_off_timeout")] = sh(
        "settings", "get", "system", "screen_off_timeout"
    )
    (out / "settings-before.json").write_text(
        json.dumps({".".join(k): v for k, v in saved.items()}, indent=2)
    )
    try:
        sh("input", "keyevent", "HOME")
        sh("input", "keyevent", "KEYCODE_WAKEUP")
        sh("wm", "dismiss-keyguard")
        if re.search(r"\n\s+showing=true\b", sh("dumpsys", "window", "policy")):
            raise RuntimeError(
                "Unlock the device before testing first-show or update behavior"
            )
        sh("settings", "put", "system", "screen_off_timeout", "300000")
        since = sh("date", "+%m-%d %H:%M:%S.000")
        sh("am", "force-stop", package)
        sh("am", "force-stop", test)
        if args.fresh:
            print(adb("uninstall", package, check=False), flush=True)
        print(adb("install", "-r", apk), flush=True)
        print(adb("install", "-r", test_apk), flush=True)
        sh("ime", "enable", ime)
        sh("settings", "put", "secure", "show_ime_with_hard_keyboard", "1")

        def launch():
            sh(
                "am",
                "start",
                "-W",
                "-f",
                "0x10008000",
                "-n",
                component,
                "--es",
                "channel",
                channel,
                "--es",
                "receiverPackage",
                package,
            )

        def ready(name):
            start = time.monotonic()
            deadline = start + 18
            state = None
            passed = False
            pixels = None
            pid = ""
            previous = None
            while time.monotonic() < deadline:
                dump = sh("dumpsys", "input_method")
                m = re.search(r"Fumo Rust surface: (.*)", dump)
                state = m.group(1) if m else None
                pid = sh("pidof", package, check=False)
                if (
                    state
                    and "shown=true" in state
                    and "holder=true" in state
                    and "pending=0" in state
                    and pid
                    and (
                        frame := re.search(
                            r"\bgeneration=(\d+).*\bpresented=(\d+)", state
                        )
                    )
                    and frame.group(1) == frame.group(2)
                ):
                    png = adb("exec-out", "screencap", "-p", binary=True)
                    pixels = inspect_surface_pixels(png, state)
                    if pixels["visible"]:
                        import hashlib
                        import io

                        from PIL import Image

                        image = Image.open(io.BytesIO(png)).convert("RGB")
                        x, y, w, h = pixels["surfaceBounds"]
                        digest = hashlib.sha256(
                            image.crop((x, y, x + w, y + h)).tobytes()
                        ).digest()
                        if digest == previous:
                            (out / (name + ".png")).write_bytes(png)
                            passed = True
                            break
                        previous = digest
                time.sleep(0.12)
            row = {
                "name": name,
                "passed": passed,
                "seconds": round(time.monotonic() - start, 3),
                "pid": pid,
                "state": state,
                "pixels": pixels,
            }
            rows.append(row)
            print(json.dumps(row), flush=True)
            if not passed:
                (out / (name + "-ime.txt")).write_text(dump)
                (out / (name + ".png")).write_bytes(
                    adb("exec-out", "screencap", "-p", binary=True)
                )
                raise RuntimeError("Keyboard never became usable: " + name)

        sh("ime", "set", other)
        launch()
        sh("ime", "set", ime)
        ready("fresh-first-show")
        for i in range(args.updates):
            check_accessibility()
            print(adb("install", "-r", apk), flush=True)
            # Keep the editor focused and the QA IME selected. Android
            # must rebind after package replacement without a force stop.
            launch()
            ready(f"update-{i:02d}-first-show")
        for i in range(args.cold_starts):
            sh("ime", "set", other)
            sh("am", "force-stop", package)
            sh("ime", "set", ime)
            ready(f"cold-{i:02d}")
        pid = sh("pidof", package)
        resources = {}
        saved[("system", "accelerometer_rotation")] = sh(
            "settings", "get", "system", "accelerometer_rotation"
        )
        saved[("system", "user_rotation")] = sh(
            "settings", "get", "system", "user_rotation"
        )
        sh("settings", "put", "system", "accelerometer_rotation", "0")
        kinds = (
            ("reshow", "home", "rotation")
            if args.skip_sleep
            else ("reshow", "home", "rotation", "wake")
        )
        for i in range(args.cycles):
            kind = kinds[i % len(kinds)]
            if kind == "reshow":
                sh("input", "keyevent", "BACK")
                launch()
                sh(
                    "am",
                    "broadcast",
                    "-a",
                    "org.furrysoftwarefoundation.fumokeyboard.PERF_CONTROL",
                    "-p",
                    test,
                    "--es",
                    "channel",
                    channel,
                    "--es",
                    "command",
                    "show",
                )
            elif kind == "home":
                sh("input", "keyevent", "HOME")
                launch()
            elif kind == "rotation":
                sh(
                    "settings",
                    "put",
                    "system",
                    "user_rotation",
                    (i // len(kinds)) % 2,
                )
                launch()
            else:
                sh("input", "keyevent", "KEYCODE_SLEEP")
                sh("input", "keyevent", "KEYCODE_WAKEUP")
                sh("wm", "dismiss-keyguard")
                launch()
            ready(f"{i:03d}-{kind}")
            check_accessibility()
            if rows[-1]["pid"] != pid:
                raise RuntimeError(
                    "Unexpected QA process restart during normal keyboard use"
                )
            if i == 0 or i % 20 == 19 or i == args.cycles - 1:
                resources[str(i)] = sh("dumpsys", "meminfo", package)
                (out / "resources.json").write_text(json.dumps(resources, indent=2))

    finally:
        if since:
            for name, command in [
                (
                    "crash",
                    (
                        "logcat",
                        "-d",
                        "-b",
                        "crash",
                        "-v",
                        "threadtime",
                        "-T",
                        since,
                    ),
                ),
                ("logcat", ("logcat", "-d", "-v", "threadtime", "-T", since)),
                ("exits", ("shell", "dumpsys", "activity", "exit-info", package)),
            ]:
                try:
                    (out / (name + ".txt")).write_text(adb(*command))
                except Exception as error:
                    print("Diagnostic capture:", error, flush=True)
        sh("input", "keyevent", "HOME", check=False)
        sh("am", "force-stop", package, check=False)
        sh("am", "force-stop", test, check=False)
        original = saved.get(("secure", "default_input_method"))
        if original and original != "null":
            sh("ime", "set", original, check=False)
        for (space, key), value in saved.items():
            sh("settings", "delete", space, key) if value == "null" else sh(
                "settings", "put", space, key, value
            )
        if not all(
            sh("settings", "get", space, key) == value
            for (space, key), value in saved.items()
        ):
            raise RuntimeError("Original device settings were not restored")
        (out / "results.json").write_text(json.dumps(rows, indent=2))
        print("Restored device settings.", flush=True)


if __name__ == "__main__":
    main()
