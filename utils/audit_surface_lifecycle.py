#!/usr/bin/env python3
"""Exercise Fumo's IME SurfaceView using only the synthetic debug editor.

Requires Pillow and app-debug + app-debug-androidTest installed. Restores changed settings
and IME selection. Detailed dumps/screenshots stay in the ignored build reports.
"""

import argparse
import io
import json
import re
import shlex
import subprocess
import time

from android_tools import device_session, report_path


def inspect_surface_pixels(png, state):
    """A valid Surface/AX tree alone cannot prove the keyboard is visible."""
    from PIL import Image

    size = re.search(r"\bsize=(\d+)x(\d+)", state or "")
    origin = re.search(r"\borigin=(-?\d+),(-?\d+)", state or "")
    if not size or not origin:
        return {"visible": False, "reason": "missing surface bounds"}
    width, height = map(int, size.groups())
    x, y = map(int, origin.groups())
    image = Image.open(io.BytesIO(png)).convert("L")
    if (
        width < 100
        or height < 100
        or x < 0
        or y < 0
        or x + width > image.width
        or y + height > image.height
    ):
        return {
            "visible": False,
            "reason": "surface not fully on screen",
            "imageSize": list(image.size),
        }
    # Inspect the letter rows, excluding toolbar and navigation-bar pixels.
    # This works for both light and dark themes and catches the reported case
    # where input still works but the SurfaceView is uniformly black/absent.
    region = image.crop((x, y + int(height * 0.18), x + width, y + int(height * 0.82)))
    histogram = region.histogram()
    count = region.width * region.height
    cumulative = 0
    for median, frequency in enumerate(histogram):
        cumulative += frequency
        if cumulative >= count / 2:
            break
    contrast = sum(
        frequency
        for value, frequency in enumerate(histogram)
        if abs(value - median) >= 32
    )
    fraction = contrast / count
    return {
        "visible": fraction >= 0.004,
        "contrastPixelFraction": fraction,
        "surfaceBounds": [x, y, width, height],
        "imageSize": list(image.size),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--device", required=True)
    parser.add_argument("--cycles", type=int, default=20)
    parser.add_argument(
        "--output",
        type=report_path,
        default="android/build/reports/rust-surface/lifecycle",
    )
    args = parser.parse_args()
    with device_session(args.device) as adb:
        run_audit(args, adb)


def run_audit(args, adb):
    args.output.mkdir(parents=True, exist_ok=True)

    def shell(*words):
        return subprocess.run(
            adb + ["shell", shlex.join(map(str, words))],
            check=True,
            capture_output=True,
            text=True,
        ).stdout

    def setting(space, key):
        return shell("settings", "get", space, key).strip()

    original = {
        ("secure", "default_input_method"): setting("secure", "default_input_method"),
        ("global", "stay_on_while_plugged_in"): setting(
            "global", "stay_on_while_plugged_in"
        ),
        ("system", "accelerometer_rotation"): setting(
            "system", "accelerometer_rotation"
        ),
        ("system", "user_rotation"): setting("system", "user_rotation"),
    }
    rows = []
    component = "org.furrysoftwarefoundation.fumokeyboard.test/org.furrysoftwarefoundation.fumokeyboard.PerfEditorActivity"
    ime_component = (
        "org.furrysoftwarefoundation.fumokeyboard/.ime.FumoInputMethodService"
    )

    def show(cycle):
        shell(
            "am",
            "start",
            "-W",
            "-f",
            "0x10008000",
            "-n",
            component,
            "--es",
            "channel",
            f"lifecycle-{cycle}",
        )
        # The editor requests its IME itself. Tap only our synthetic editor if
        # Android has retained focus without issuing another show request.
        shell("input", "tap", "400", "350")

    try:
        shell("settings", "put", "global", "stay_on_while_plugged_in", "15")
        shell("input", "keyevent", "KEYCODE_WAKEUP")
        shell("ime", "set", ime_component)
        for cycle in range(args.cycles):
            kind = ("reopen", "home", "screen", "rotation")[cycle % 4]
            if cycle:
                if kind == "reopen":
                    shell("input", "keyevent", "BACK")
                elif kind == "home":
                    shell("input", "keyevent", "HOME")
                elif kind == "screen":
                    shell("input", "keyevent", "KEYCODE_SLEEP")
                    time.sleep(0.25)
                    shell("input", "keyevent", "KEYCODE_WAKEUP")
                else:
                    shell("settings", "put", "system", "accelerometer_rotation", "0")
                    shell(
                        "settings", "put", "system", "user_rotation", (cycle // 4) % 2
                    )
                time.sleep(0.15)
            show(cycle)
            deadline = time.monotonic() + 5
            while True:
                dump = shell("dumpsys", "input_method")
                marker = "Input method service state for org.furrysoftwarefoundation.fumokeyboard.ime."
                own = dump[dump.find(marker) :] if marker in dump else ""
                shown = "mIsInputViewShown=true" in own and "mWindowVisible=true" in own
                layers = shell("dumpsys", "SurfaceFlinger", "--list")
                listed = "SurfaceView[InputMethod](BLAST)" in layers
                state = re.search(r"Fumo Rust surface: (.*)", own)
                ready = (
                    shown
                    and listed
                    and state
                    and "holder=true" in state.group(1)
                    and "pending=0" in state.group(1)
                )
                pixels = None
                if ready:
                    png = subprocess.run(
                        adb + ["exec-out", "screencap", "-p"],
                        check=True,
                        capture_output=True,
                    ).stdout
                    pixels = inspect_surface_pixels(png, state.group(1))
                    ready = pixels["visible"]
                    (args.output / f"cycle-{cycle:02d}.png").write_bytes(png)
                if ready or time.monotonic() > deadline:
                    break
                time.sleep(0.1)
            row = {
                "cycle": cycle,
                "transition": kind,
                "shown": shown,
                "surface": listed,
                "state": state.group(1) if state else None,
                "pixels": pixels,
                "passed": bool(ready),
            }
            rows.append(row)
            print(json.dumps(row), flush=True)
            if not ready:
                (args.output / "failure-ime.txt").write_text(dump)
                (args.output / "failure-layers.txt").write_text(layers)
                break
        (args.output / "last.png").write_bytes(
            subprocess.run(
                adb + ["exec-out", "screencap", "-p"], check=True, capture_output=True
            ).stdout
        )
    finally:
        for (space, key), value in original.items():
            if key == "default_input_method":
                if value and value != "null":
                    shell("ime", "set", value)
            elif value == "null":
                shell("settings", "delete", space, key)
            else:
                shell("settings", "put", space, key, value)
        (args.output / "results.json").write_text(
            json.dumps(
                {
                    "cycles": rows,
                    "restored": {f"{s}.{k}": v for (s, k), v in original.items()},
                },
                indent=2,
            )
            + "\n"
        )
    if len(rows) != args.cycles or not all(row["passed"] for row in rows):
        raise SystemExit("Surface lifecycle audit failed; inspect ignored report.")


if __name__ == "__main__":
    main()
