#!/usr/bin/env python3
"""Recapture tablet profiles, rejecting unfinished display transactions.

Run only during an exclusive device handoff. The current Fumo appearance must
use Automatic tablet layout, the default keyboard height, and the supplied cap
color. This script changes no appearance preferences. It selects the declared
English subtype and opens only the synthetic external editor. Both preference
namespaces and Android display/IME settings are restored and checked afterward.

Offline: --validate path.png; live: --capture --device SERIAL --output DIRECTORY.
The default is640dp portrait; --profile all captures the complete six-profile
matrix. Expected positions include the measured50dp/54dp bottom-space repair.
Pillow, NumPy and OpenCV are required.
"""

import argparse
import hashlib
import io
import json
import re
import shlex
import subprocess
import time
import uuid
import xml.etree.ElementTree as ET
from pathlib import Path

from android_tools import app_path_exists, device_session, report_path

# (physical override width,height,dpi,rotation; expected q x,y,width,height,last x)
PROFILES = {
    "small-tablet-portrait": (1600, 2560, 400, 0, 37, 1890, 130, 109, 1432),
    "small-tablet-landscape": (1600, 2560, 400, 1, 118, 930, 110, 109, 2333),
    "tablet-portrait": (1600, 2560, 320, 0, 70, 2024, 88, 87, 1442),
    "tablet-landscape": (1600, 2560, 320, 1, 94, 1064, 88, 87, 2378),
    "large-tablet-portrait": (2400, 3840, 480, 0, 36, 2904, 159, 161, 2205),
    "large-tablet-landscape": (2400, 3840, 480, 1, 72, 1464, 159, 161, 3609),
}


def same_ime(actual, expected):
    def canonical(value):
        package, separator, component = value.partition("/")
        return (
            (package, package + component if component.startswith(".") else component)
            if separator
            else None
        )

    return canonical(actual) is not None and canonical(actual) == canonical(expected)


def inspect_ime_hierarchy(xml, package):
    """Identify native keys inside the default-display IME, never the app root.

    AOSP15 `uiautomator dump` defaults to getRootInActiveWindow(). The
    `--windows` path returns <displays> and enables interactive-window retrieval.
    A platform-owned parent node is allowed; actual key-node packages must match.
    """
    root = ET.fromstring(xml)
    display = next((d for d in root.findall("display") if d.get("id") == "0"), None)
    windows = (
        []
        if display is None
        else [w for w in display.iter("window") if w.get("type") == "TYPE_INPUT_METHOD"]
    )
    observations = []
    for window in windows:
        nodes = list(window.iter("node"))
        native = [node for node in nodes if node.get("package") == package]
        labels = {node.get("text", "").casefold() for node in native}
        labels.update(node.get("content-desc", "").casefold() for node in native)
        observations.append(
            {
                "id": window.get("id"),
                "type": window.get("type"),
                "bounds": window.get("bounds"),
                "packages": sorted({n.get("package", "") for n in nodes}),
                "nativeQwertyKeys": sorted(set("qwertyuiop").intersection(labels)),
                "valid": set("qwertyuiop").issubset(labels),
            }
        )
    valid = any(window["valid"] for window in observations)
    return {
        "valid": valid,
        "windows": observations,
        "reason": ""
        if valid
        else "No default-display TYPE_INPUT_METHOD window exposes Fumo-owned QWERTY keys; use uiautomator dump --windows",
    }


def inspect_png(data, color=(43, 42, 34), profile="small-tablet-portrait"):
    import cv2
    import numpy as np
    from PIL import Image

    image = Image.open(io.BytesIO(data)).convert("RGB")
    width, height = image.size
    pw, ph, dpi, rotation, qx, qy, qw, qh, last_x = PROFILES[profile]
    expected_size = (ph, pw) if rotation else (pw, ph)
    result = {
        "profile": profile,
        "imageSize": [width, height],
        "expectedImageSize": list(expected_size),
        "expectedQWidth": qw,
        "expectedRowTop": qy,
        "dpi": dpi,
        "capColor": list(color),
        "validSettledCapture": False,
        "firstRowFillBounds": [],
    }
    if image.size != expected_size:
        result["rejectedBecause"] = (
            "Compositor dimensions have not reached the requested orientation"
        )
        return result
    mask = np.all(np.asarray(image) == color, axis=2).astype("uint8")
    _, _, stats, _ = cv2.connectedComponentsWithStats(mask)
    caps = [
        list(map(int, row[:4]))
        for row in stats[1:]
        if row[4] > 100 and 20 < row[2] < width / 3 and row[3] > 20
    ]
    # Test the target row, not the first cap-colored pixels in an old frame.
    keys = sorted(row for row in caps if abs(row[1] - qy) <= 3)
    result["firstRowFillBounds"] = keys
    valid = (
        len(keys) == 10
        and all(abs(row[2] - qw) <= 3 for row in keys)
        and all(abs(row[3] - qh) <= 3 for row in keys)
        and abs(keys[0][0] - qx) <= 3
        and abs(keys[-1][0] - last_x) <= 3
    )
    result["validSettledCapture"] = valid
    if not valid:
        result["rejectedBecause"] = (
            "Ten expected q-row caps have not reached the requested size/position"
        )
    return result


def capture(args, prefix):
    package = "org.furrysoftwarefoundation.fumokeyboard"
    fumo = package + "/.ime.FumoInputMethodService"

    def run(*parts, check=True):
        return subprocess.run(prefix + list(parts), check=check, capture_output=True)

    def shell(*parts, check=True):
        return (
            run("shell", shlex.join(map(str, parts)), check=check)
            .stdout.decode()
            .strip()
        )

    settings = {
        "secure": (
            "default_input_method",
            "selected_input_method_subtype",
            "input_methods_subtype_history",
            "enabled_input_methods",
        ),
        "system": ("accelerometer_rotation", "user_rotation"),
        "global": ("stay_on_while_plugged_in",),
    }

    def state():
        return {
            ns: {key: shell("settings", "get", ns, key) for key in keys}
            for ns, keys in settings.items()
        }

    def put(ns, key, value):
        if value == "null":
            shell("settings", "delete", ns, key)
        else:
            shell("settings", "put", ns, key, value)

    original = state()
    methods = shell("ime", "list", "-s").splitlines()
    fallback = next(
        (method for method in methods if not method.startswith(package + "/")), None
    )
    if not fallback:
        raise RuntimeError(
            "An alternative enabled IME is required to safely restore preferences"
        )
    size, density = shell("wm", "size"), shell("wm", "density")
    rotation = shell("wm", "user-rotation")
    user = shell("am", "get-current-user")
    if not user.isdigit():
        raise RuntimeError("Invalid Android user")
    output = args.output
    output.mkdir(parents=True, exist_ok=True)
    receipt = {
        "purpose": "Fenced tablet geometry recapture; no FPS claim",
        "original": {
            "settings": original,
            "size": size,
            "density": density,
            "rotation": rotation,
        },
        "capture": None,
        "captures": [],
        "fenceAttempts": {},
        "identityChecks": {},
        "selectionEvents": [],
        "restored": None,
    }
    backups = []
    hierarchy_path = f"/data/local/tmp/fumo-tablet-portrait-{uuid.uuid4().hex}.xml"

    def select_ime(method):
        shell("ime", "set", method)
        selected = shell("settings", "get", "secure", "default_input_method")
        receipt["selectionEvents"].append({"requested": method, "selected": selected})
        if not same_ime(selected, method):
            raise RuntimeError(
                f"IME selection did not take effect: requested {method}, selected {selected}"
            )

    def capture_profile(profile):
        pw, ph, dpi, rotation_value, *_ = PROFILES[profile]
        shell("wm", "size", f"{pw}x{ph}")
        shell("wm", "density", dpi)
        shell("wm", "user-rotation", "lock", rotation_value)
        select_ime(fallback)
        accepted = False
        shell("settings", "put", "secure", "selected_input_method_subtype", 1001)
        select_ime(fumo)
        shell(
            "am",
            "start",
            "-W",
            "-f",
            "0x10008000",
            "-n",
            package + ".test/" + package + ".PerfEditorActivity",
            "--es",
            "channel",
            "tablet-portrait-recapture",
            "--es",
            "receiverPackage",
            package,
        )
        shell("input", "tap", 400, 400)
        deadline, previous, consecutive, attempts = (
            time.monotonic() + args.timeout,
            None,
            0,
            [],
        )
        receipt["fenceAttempts"][profile] = attempts
        while time.monotonic() < deadline:
            png = run("exec-out", "screencap", "-p").stdout
            inspected = inspect_png(png, args.cap_color, profile)
            attempts.append(inspected)
            signature = inspected["firstRowFillBounds"]
            consecutive = (
                consecutive + 1
                if inspected["validSettledCapture"] and signature == previous
                else int(inspected["validSettledCapture"])
            )
            previous = signature
            if consecutive >= 2:
                shell("rm", "-f", hierarchy_path)
                shell("uiautomator", "dump", "--windows", hierarchy_path)
                xml = shell("cat", hierarchy_path)
                default_ime = shell("settings", "get", "secure", "default_input_method")
                (output / (profile + "-identity-windows.xml")).write_text(xml + "\n")
                (output / (profile + "-identity-frame.png")).write_bytes(png)
                identity = inspect_ime_hierarchy(xml, package)
                identity["defaultInputMethod"] = default_ime
                identity["selectedFumo"] = same_ime(default_ime, fumo)
                receipt["identityChecks"][profile] = identity
                # Preserve the observed identity before any assertion/restoration.
                # Check the active IME as well as key dimensions.
                (output / (profile + "-identity-ime.txt")).write_text(
                    shell("dumpsys", "input_method") + "\n"
                )
                if not identity["valid"] or not identity["selectedFumo"]:
                    raise RuntimeError(
                        "IME identity fence failed: " + json.dumps(identity)
                    )
                # The hierarchy query can overlap a window update. Fence again
                # before accepting the actual stored screenshot.
                png = run("exec-out", "screencap", "-p").stdout
                inspected = inspect_png(png, args.cap_color, profile)
                if (
                    not inspected["validSettledCapture"]
                    or inspected["firstRowFillBounds"] != signature
                ):
                    consecutive = 0
                    continue
                default_ime = shell("settings", "get", "secure", "default_input_method")
                if not same_ime(default_ime, fumo):
                    raise RuntimeError("Expected active Fumo IME, found " + default_ime)
                name = "fumo-auto-" + profile
                (output / (name + ".png")).write_bytes(png)
                (output / (name + "-ime.txt")).write_text(
                    shell("dumpsys", "input_method") + "\n"
                )
                receipt["capture"] = dict(
                    inspected,
                    name=name,
                    pngSha256=hashlib.sha256(png).hexdigest(),
                    size=shell("wm", "size"),
                    density=shell("wm", "density"),
                    rotation=shell("wm", "user-rotation"),
                    attempts=len(attempts),
                    defaultInputMethod=default_ime,
                    accessibilityPackage=package,
                    selectedSubtype=shell(
                        "settings", "get", "secure", "selected_input_method_subtype"
                    ),
                )
                receipt["captures"].append(receipt["capture"])
                accepted = True
                break
        receipt["fenceAttempts"][profile] = attempts
        if not accepted:
            raise RuntimeError(
                "Timed out: no two consecutive correct orientation/key-row frames; no screenshot accepted"
            )

    def restore():
        shell("rm", "-f", hierarchy_path)
        # Retain raw backups on any restore failure so recovery remains possible.
        select_ime(fallback)
        shell("am", "force-stop", package)
        for path, backup, exists, _ in backups:
            shell("run-as", package, "cp", backup, path) if exists else shell(
                "run-as", package, "rm", "-f", path
            )
        override = re.search(r"Override size: (\S+)", size)
        shell("wm", "size", override.group(1) if override else "reset")
        override = re.search(r"Override density: (\d+)", density)
        shell("wm", "density", override.group(1) if override else "reset")
        if rotation.startswith("free"):
            shell("wm", "user-rotation", "free")
        else:
            locked = re.search(r"lock\s+(\d+)", rotation)
            if not locked:
                raise RuntimeError(
                    "Unrecognized original rotation; backups retained: " + rotation
                )
            shell("wm", "user-rotation", "lock", locked.group(1))
        for ns, values in original.items():
            for key, value in values.items():
                if key != "default_input_method":
                    put(ns, key, value)
        select_ime(original["secure"]["default_input_method"])
        shell("input", "keyevent", "HOME")
        for key in settings["secure"]:
            if key != "default_input_method":
                put("secure", key, original["secure"][key])
        checked = []
        for path, backup, exists, digest in backups:
            actual_exists = app_path_exists(shell, package, path)
            actual = (
                shell("run-as", package, "sha256sum", path).split()[0]
                if actual_exists
                else None
            )
            checked.append(
                {
                    "path": path,
                    "existed": actual_exists,
                    "sha256": actual,
                    "verified": actual_exists == exists and actual == digest,
                }
            )
        receipt["restored"] = {
            "settings": state(),
            "size": shell("wm", "size"),
            "density": shell("wm", "density"),
            "rotation": shell("wm", "user-rotation"),
            "preferences": checked,
        }
        (output / "portrait-recapture.json").write_text(
            json.dumps(receipt, indent=2) + "\n"
        )
        assert receipt["restored"]["settings"] == original, (
            "Android settings were not restored"
        )
        assert (
            receipt["restored"]["size"] == size
            and receipt["restored"]["density"] == density
        ), "Display was not restored"
        assert receipt["restored"]["rotation"] == rotation, (
            "Rotation mode was not restored"
        )
        assert all(row["verified"] for row in checked), (
            "Preference restore failed; retained raw cache backups"
        )
        for _, backup, exists, _ in backups:
            if exists:
                shell("run-as", package, "rm", "-f", backup)

    try:
        select_ime(fallback)
        shell("am", "force-stop", package)
        for context in ("user", "user_de"):
            path = f"/data/{context}/{user}/{package}/files/datastore/keyboard_preferences.preferences_pb"
            exists = app_path_exists(shell, package, path)
            digest = (
                shell("run-as", package, "sha256sum", path).split()[0]
                if exists
                else None
            )
            backup = f"cache/tablet-portrait-{uuid.uuid4().hex}.pb"
            if exists:
                shell("run-as", package, "cp", path, backup)
            backups.append((path, backup, exists, digest))
        receipt["preferences"] = [
            {"path": p, "existed": e, "sha256": d} for p, _, e, d in backups
        ]
        apk = shell("pm", "path", package).splitlines()[0].removeprefix("package:")
        receipt["apkSha256"] = shell("sha256sum", apk).split()[0]
        selected = getattr(args, "profile", "small-tablet-portrait")
        profiles = list(PROFILES) if selected == "all" else [selected]
        for profile in profiles:
            capture_profile(profile)
    finally:
        restore()
    print(json.dumps(receipt["captures"], indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--validate",
        type=Path,
        help="Validate an existing screenshot without contacting adb",
    )
    mode.add_argument(
        "--capture", action="store_true", help="Use an exclusively handed-over phone"
    )
    parser.add_argument("--device")
    parser.add_argument(
        "--profile", choices=[*PROFILES, "all"], default="small-tablet-portrait"
    )
    parser.add_argument(
        "--output",
        type=report_path,
        default="android/build/reports/rust-surface/tablet-portrait-recapture",
    )
    parser.add_argument("--timeout", type=float, default=30)
    parser.add_argument(
        "--cap-color",
        type=lambda value: tuple(map(int, value.split(","))),
        default=(43, 42, 34),
    )
    args = parser.parse_args()
    if len(args.cap_color) != 3 or not all(
        0 <= component <= 255 for component in args.cap_color
    ):
        parser.error("--cap-color must contain three 0..255 RGB components")
    if args.validate:
        if args.profile == "all":
            parser.error("--validate requires a single --profile")
        inspected = inspect_png(
            args.validate.read_bytes(), args.cap_color, args.profile
        )
        print(json.dumps(inspected, indent=2))
        return 0 if inspected["validSettledCapture"] else 1
    if not args.device or args.timeout <= 0:
        parser.error("--capture requires --device and positive --timeout")
    with device_session(args.device) as prefix:
        capture(args, prefix)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
