"""Run standalone Chinese decoder/adaptive audits without changing the installed app.

Build first with cargo ndk --platform 34 -t arm64-v8a test --release --offline
-p ime-pinyin --no-run. Coordinate the CPU window with any simultaneous frame
capture before running this script. No app installation, restart, IME selection,
settings changes or model downloads are performed.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import time
from pathlib import Path

from android_tools import device_session, report_path

ROOT = Path(__file__).resolve().parents[1]


def newest_binary(prefix: str) -> Path:
    folder = ROOT / "ime-engine/target/aarch64-linux-android/release/deps"
    binaries = []
    for path in folder.glob(prefix + "-*"):
        if path.is_file() and path.suffix == "":
            with path.open("rb") as handle:
                if handle.read(4) == b"\x7fELF":
                    binaries.append(path)
    return max(binaries, key=lambda path: path.stat().st_mtime_ns)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--output", type=report_path, required=True)
    parser.add_argument(
        "--with-expressions",
        action="store_true",
        help="Also run the standalone ime-emoji correctness/fresh-process audit",
    )
    args = parser.parse_args()
    with device_session(args.serial) as adb:
        run_audit(args, adb)


def run_audit(args, adb):
    args.output.mkdir(parents=True, exist_ok=True)
    remote = f"/data/local/tmp/fumo-chinese-audit-{os.getpid()}"
    metadata = {
        "unix_time": time.time(),
        "native_profile": "release matching Android debug native optimization",
    }
    for key in ["ro.build.version.release", "ro.product.cpu.abi"]:
        metadata[key] = subprocess.check_output(
            adb + ["shell", "getprop", key], text=True
        ).strip()
    binaries = {
        "decoder": newest_binary("ime_pinyin"),
        "adaptive": newest_binary("adaptive_latency"),
    }
    if args.with_expressions:
        binaries["expressions"] = newest_binary("ime_emoji")
    metadata["native_binaries"] = {
        name: {
            "path": str(path.relative_to(ROOT)),
            "bytes": path.stat().st_size,
            "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        }
        for name, path in binaries.items()
    }
    (args.output / "device.json").write_text(json.dumps(metadata, indent=2) + "\n")
    subprocess.run(adb + ["shell", "mkdir", "-p", remote], check=True)
    try:
        for name, path in binaries.items():
            subprocess.run(adb + ["push", str(path), remote + "/" + name], check=True)
            subprocess.run(
                adb + ["shell", "chmod", "700", remote + "/" + name], check=True
            )
        cases = [
            ("correctness", "decoder", ["--test-threads=1"]),
            (
                "packed-cold",
                "decoder",
                [
                    "packed_dictionary_latency_audit",
                    "--ignored",
                    "--nocapture",
                    "--test-threads=1",
                ],
            ),
            (
                "decoder-latency",
                "decoder",
                [
                    "native_candidate_latency_audit",
                    "--ignored",
                    "--nocapture",
                    "--test-threads=1",
                ],
            ),
            (
                "first-swipe",
                "decoder",
                [
                    "native_first_swipe_latency_audit",
                    "--ignored",
                    "--nocapture",
                    "--test-threads=1",
                ],
            ),
            (
                "adaptive-latency",
                "adaptive",
                [
                    "native_adaptive_model_latency_audit",
                    "--ignored",
                    "--nocapture",
                    "--test-threads=1",
                ],
            ),
        ]
        if args.with_expressions:
            cases += [
                ("expression-correctness", "expressions", ["--test-threads=1"]),
                (
                    "expression-cold",
                    "expressions",
                    [
                        "expression_startup_latency_audit",
                        "--ignored",
                        "--nocapture",
                        "--test-threads=1",
                    ],
                ),
            ]
        for name, binary, options in cases:
            begin = time.monotonic()
            result = subprocess.run(
                adb
                + ["shell", "env", "TMPDIR=" + remote, remote + "/" + binary]
                + options,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                timeout=120,
            )
            (args.output / (name + ".txt")).write_text(result.stdout)
            print(
                f"{name}: exit={result.returncode} elapsed_s={time.monotonic() - begin:.3f}",
                flush=True,
            )
            if result.returncode:
                raise RuntimeError(
                    f"{name} failed; see {args.output / (name + '.txt')}"
                )
    finally:
        subprocess.run(adb + ["shell", "rm", "-rf", remote], check=True)


if __name__ == "__main__":
    main()
