"""Feed a reference WAV through the emulator microphone and capture live IME evidence.

Focus a disposable text field first. Audio is routed through a temporary virtual
source; the physical microphone is never selected for this probe.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import time
from pathlib import Path

from android_tools import device_session, report_path
from android_ui import Device, default_adb


def command(*arguments: str) -> str:
    return subprocess.run(
        arguments, check=True, capture_output=True, text=True
    ).stdout.strip()


def probe(
    device: Device, wave: Path, destination: Path, mic_x: int, mic_y: int
) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    original_source = command("pactl", "get-default-source")
    sink = f"fumo_speech_probe_{os.getpid()}"
    module = command("pactl", "load-module", "module-null-sink", f"sink_name={sink}")
    playback: subprocess.Popen[bytes] | None = None
    try:
        command("pactl", "set-default-source", f"{sink}.monitor")
        device.run("emu", "avd", "hostmicon")
        device.run("shell", "input", "tap", str(mic_x), str(mic_y))
        time.sleep(0.5)
        playback = subprocess.Popen(["paplay", f"--device={sink}", str(wave)])
        frame = 0
        while playback.poll() is None:
            device.screenshot(destination / f"listening-{frame:02}.png")
            frame += 1
            time.sleep(1)
        if playback.returncode != 0:
            raise RuntimeError(f"Reference playback failed: {playback.returncode}")
        device.run("shell", "input", "tap", str(mic_x), str(mic_y))
        time.sleep(3)
        device.screenshot(destination / "finished.png")
        (destination / "editor-nodes.txt").write_text(
            repr(device.nodes()), encoding="utf-8"
        )
        time.sleep(2)
        device.screenshot(destination / "retained.png")
    finally:
        if playback is not None and playback.poll() is None:
            playback.terminate()
            playback.wait(timeout=5)
        try:
            device.run("emu", "avd", "hostmicoff")
        finally:
            try:
                command("pactl", "set-default-source", original_source)
            finally:
                command("pactl", "unload-module", module)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wave", type=Path)
    parser.add_argument("destination", type=report_path)
    parser.add_argument("--mic-x", type=int, required=True)
    parser.add_argument("--mic-y", type=int, required=True)
    parser.add_argument("--serial", required=True)
    args = parser.parse_args()
    if not args.serial.startswith("emulator-"):
        parser.error(
            "The virtual microphone probe requires an explicitly authorized emulator"
        )
    adb = default_adb()
    with device_session(args.serial, str(adb)):
        probe(
            Device(adb, args.serial),
            args.wave,
            args.destination,
            args.mic_x,
            args.mic_y,
        )


if __name__ == "__main__":
    main()
