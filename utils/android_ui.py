"""Capture Android UI evidence using adb without third-party Python packages."""

from __future__ import annotations

import argparse
import shutil
import subprocess
import uuid
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path

from android_tools import device_session, report_path, sdk_path


@dataclass(frozen=True)
class Device:
    adb: Path
    serial: str

    def run(self, *arguments: str) -> bytes:
        return subprocess.run(
            [str(self.adb), "-s", self.serial, *arguments],
            check=True,
            capture_output=True,
        ).stdout

    def screenshot(self, destination: Path) -> None:
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(self.run("exec-out", "screencap", "-p"))

    def nodes(self) -> list[dict[str, str]]:
        remote = f"/data/local/tmp/fumo-ui-{uuid.uuid4().hex}.xml"
        try:
            self.run("shell", "uiautomator", "dump", remote)
            root = ET.fromstring(self.run("shell", "cat", remote))
        finally:
            self.run("shell", "rm", "-f", remote)
        return [
            {
                key: node.get(key, "")
                for key in ("text", "content-desc", "bounds", "selected", "checked")
            }
            for node in root.iter("node")
            if node.get("text") or node.get("content-desc")
        ]


def default_adb() -> Path:
    try:
        sdk = sdk_path()
    except RuntimeError:
        sdk = Path.home() / "Android" / "Sdk"
    executable = sdk / "platform-tools" / "adb"
    if executable.is_file():
        return executable
    return Path(shutil.which("adb") or executable)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", type=Path, default=default_adb())
    parser.add_argument("--serial", required=True)
    parser.add_argument("--screenshot", type=report_path)
    parser.add_argument("--nodes", action="store_true")
    args = parser.parse_args()
    if not args.screenshot and not args.nodes:
        parser.error("choose --screenshot and/or --nodes")
    with device_session(args.serial, str(args.adb)):
        capture(Device(args.adb, args.serial), args)


def capture(device: Device, args: argparse.Namespace) -> None:
    if args.screenshot:
        device.screenshot(args.screenshot)
        print(args.screenshot.resolve())
    if args.nodes:
        for node in device.nodes():
            print(node)


if __name__ == "__main__":
    main()
