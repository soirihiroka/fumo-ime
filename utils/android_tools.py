"""Host-side Android SDK discovery and explicit test-device selection."""

import argparse
import fcntl
import json
import os
import re
import subprocess
from collections.abc import Callable
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEVICE_CONFIG = ROOT / ".android-test-device.json"


def sdk_path() -> Path:
    properties = ROOT / "android/local.properties"
    if properties.is_file():
        for line in properties.read_text().splitlines():
            key, _, value = line.partition("=")
            if key.strip() == "sdk.dir" and value.strip():
                return Path(value.strip())
    for key in ("ANDROID_HOME", "ANDROID_SDK_ROOT"):
        if os.environ.get(key):
            return Path(os.environ[key])
    raise RuntimeError("Set ANDROID_HOME or sdk.dir in android/local.properties")


def build_tool(name: str) -> Path:
    tools = (sdk_path() / "build-tools").glob(f"*/{name}")
    candidates = [
        p
        for p in tools
        if p.is_file() and re.fullmatch(r"\d+(?:\.\d+)*", p.parent.name)
    ]
    if not candidates:
        raise RuntimeError(f"Install Android SDK build-tools containing {name}")
    return max(candidates, key=lambda p: tuple(map(int, p.parent.name.split("."))))


def report_path(value: str | Path) -> Path:
    """Argparse converter for diagnostic output, before connecting to ADB."""
    path = Path(value).resolve()
    if (
        path.is_relative_to(ROOT)
        and subprocess.run(
            ["git", "check-ignore", "--quiet", "--", str(path)], cwd=ROOT
        ).returncode
        != 0
    ):
        raise argparse.ArgumentTypeError(
            "Choose an ignored report destination such as android/build/reports/"
        )
    return path


def authorized_target(serial: str) -> tuple[str, str]:
    try:
        config = json.loads(DEVICE_CONFIG.read_text())
    except (OSError, ValueError) as error:
        raise RuntimeError(
            "Missing or invalid local test device configuration"
        ) from error
    if (
        not isinstance(config, dict)
        or not all(
            isinstance(config.get(k), str) and config[k].strip()
            for k in ("serial", "manufacturer", "model")
        )
        or not re.fullmatch(r"[A-Za-z0-9_.:-]+", serial)
        or config["serial"] != serial
    ):
        raise RuntimeError("Select the explicitly authorized test device")
    return config["manufacturer"], config["model"]


@contextmanager
def device_session(serial: str, executable: str = "adb"):
    """Never enter the caller's setup or cleanup on an unverified device."""
    manufacturer, model = authorized_target(serial)
    with open(f"/tmp/fumo-device-{serial}.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        listing = subprocess.check_output(
            [executable, "devices", "-l"], text=True, timeout=15
        )
        if (
            sum(line.split()[:2] == [serial, "device"] for line in listing.splitlines())
            != 1
        ):
            raise RuntimeError("Approved device must be connected and ready")
        adb = [executable, "-s", serial]

        def prop(key: str) -> str:
            return subprocess.check_output(
                [*adb, "shell", "getprop", key], text=True, timeout=15
            ).strip()

        if (
            prop("ro.product.manufacturer").casefold() != manufacturer.casefold()
            or prop("ro.product.model") != model
        ):
            raise RuntimeError("Test device identity mismatch")
        yield adb


def app_path_exists(
    shell: Callable[..., str], package: str, path: str, *, directory: bool = False
) -> bool:
    """Only a successful run-as probe may report a missing backup source."""
    kind = "-d" if directory else "-f"
    probe = (
        'if [ -L "$1" ]; then exit 1; '
        f'elif [ {kind} "$1" ]; then echo present; '
        'elif [ ! -e "$1" ]; then echo absent; '
        "else exit 1; fi"
    )
    result = shell("run-as", package, "sh", "-c", probe, "probe", path)
    if result not in ("present", "absent"):
        raise RuntimeError("Could not verify app data before backup or restore")
    return result == "present"
