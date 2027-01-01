"""Fresh-process offline Latin/Japanese CPU audit; no app/settings/UI changes.

Build profile_alphabetic_cold for arm64 with cargo ndk first. Coordinate the
exclusive phone CPU window before running; foreground frame captures must stop.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import time
from pathlib import Path

from android_tools import device_session, report_path

ROOT = Path(__file__).resolve().parents[1]
LOCALES = "en-US de-DE es-ES fr-FR it-IT pt-BR ru-RU cs-CZ da-DK el-GR fi-FI hr-HR lt-LT lv-LV nb-NO nl-NL pl-PL pt-PT ro-RO sl-SI sr-RS sv-SE tr-TR".split()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--output", type=report_path, required=True)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--locales", nargs="+", choices=LOCALES, default=LOCALES)
    parser.add_argument("--skip-japanese", action="store_true")
    parser.add_argument("--skip-prefixes", action="store_true")
    parser.add_argument("--samples", type=int, choices=range(2, 258), metavar="2..257")
    parser.add_argument(
        "--binary",
        type=Path,
        default=ROOT
        / "ime-engine/target/aarch64-linux-android/release/examples/profile_alphabetic_cold",
    )
    args = parser.parse_args()
    if not 1 <= args.repeats <= 10:
        parser.error("--repeats must be between 1 and 10")
    with device_session(args.serial) as adb:
        run_audit(args, adb)


def run_audit(args, adb):
    args.output.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve()
    remote = f"/data/local/tmp/fumo-alphabetic-audit-{os.getpid()}-{time.time_ns()}"

    def capture(*parts: str, check: bool = True) -> str:
        return subprocess.run(
            adb + list(parts),
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=check,
        ).stdout

    metadata = {
        "unix_time": time.time(),
        "locales": args.locales,
        "repeats": args.repeats,
        "latin_trace_samples": args.samples,
        "native_profile": "release/O3, same native optimization as debug APK",
        "scope": "Standalone decoder/model CPU; physical native-layout geometry, no JNI/editor/render scheduling. Every invocation is a fresh process; OS file cache is not cleared.",
        "binary": {
            "path": str(binary.relative_to(ROOT))
            if binary.is_relative_to(ROOT)
            else binary.name,
            "bytes": binary.stat().st_size,
            "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        },
        "receipts": {
            str(path.relative_to(ROOT)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in [
                ROOT / "ime-engine/data/latin-dictionaries/sources.json",
                ROOT / "ime-engine/data/japanese-lexicon/sources.json",
                ROOT / "ime-engine/data/japanese-lexicon/swipe-sources.json",
                ROOT / "ime-engine/data/pinyin-swipe/sources.json",
            ]
        },
    }
    for prop in ["ro.build.version.release", "ro.product.cpu.abi"]:
        metadata[prop] = capture("shell", "getprop", prop).strip()
    metadata["display_density"] = capture("shell", "wm", "density")
    (args.output / "device.json").write_text(json.dumps(metadata, indent=2) + "\n")
    (args.output / "thermal-before.txt").write_text(
        capture("shell", "dumpsys", "thermalservice", check=False)
    )
    rows = []
    capture("shell", "mkdir", "-p", remote)
    try:
        print(capture("push", str(binary), remote + "/audit"), flush=True)
        capture("shell", "chmod", "700", remote + "/audit")
        workloads = [
            (tag, [tag, "--incremental", "--positioned"]) for tag in args.locales
        ]
        if args.samples is not None:
            for _, argv in workloads:
                argv.extend(["--samples", str(args.samples)])
        if not args.skip_japanese:
            workloads += [("ja-kana", ["ja-kana"]), ("ja-glide", ["ja-glide"])]
        if not args.skip_prefixes:
            workloads += [
                (
                    tag + "-prefix",
                    [tag, word, "--incremental", "--positioned", "--typing-only"],
                )
                for tag, word in [
                    ("en-US", "actuallykeyboard"),
                    ("nl-NL", "veranderingen"),
                    ("de-DE", "verschiedenen"),
                    ("fi-FI", "kiitoksia"),
                ]
            ]
        for name, argv in workloads:
            for iteration in range(args.repeats):
                output = capture("shell", remote + "/audit", *argv)
                (args.output / f"{name}-{iteration}.txt").write_text(output)
                metrics = {
                    key: int(value)
                    for key, value in re.findall(r"(\w+_us)=(\d+)", output)
                }
                if name == "ja-glide":
                    metrics["first_glide_us"] = int(
                        re.search(r"\bus=(\d+)", output).group(1)
                    )
                incremental = re.search(
                    r"Latin incremental [^\n]+: (\[[\d, ]+\])", output
                )
                rows.append(
                    {
                        "workload": name,
                        "iteration": iteration,
                        **metrics,
                        "incremental_us": json.loads(incremental.group(1))
                        if incremental
                        else [],
                    }
                )
                print(name, iteration, json.dumps(metrics), flush=True)
                (args.output / "results.json").write_text(
                    json.dumps(rows, indent=2) + "\n"
                )
        (args.output / "thermal-after.txt").write_text(
            capture("shell", "dumpsys", "thermalservice", check=False)
        )
    finally:
        capture("shell", "rm", "-f", remote + "/audit", check=False)
        capture("shell", "rmdir", remote, check=False)


if __name__ == "__main__":
    main()
