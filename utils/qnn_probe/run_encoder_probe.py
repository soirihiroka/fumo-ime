#!/usr/bin/env python3
"""Run one verified exact-shape fixture in the isolated, already-installed probe.

Never installs APKs, changes the selected keyboard, or accesses normal app data.
The output directory must be ignored by Git. Requires an exclusive device lane.
"""

import argparse
import hashlib
import io
import json
import shlex
import subprocess
import sys
import tarfile
from pathlib import Path

# Also support running the script directly from the repository root.
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from android_tools import device_session, report_path

PACKAGE = "org.furrysoftwarefoundation.fumokeyboard.qnnprobe"
REMOTE = "cache/onnx-encoder-exact-136"
TEST = "org.furrysoftwarefoundation.fumokeyboard.QnnEncoderExactShapeTest"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--output", type=report_path, required=True)
    parser.add_argument("--fp16", choices=("0", "1"))
    parser.add_argument(
        "--cpu-ops", help="Diagnostic comma-separated CPU op affinities"
    )
    parser.add_argument(
        "--cpu-sweep",
        action="store_true",
        help="CPU-only aligned-domain test; does not claim HTP execution",
    )
    parser.add_argument(
        "--context-cache",
        action="store_true",
        help="Generate, verify compatibility and reopen a real QNN EP context",
    )
    parser.add_argument(
        "--load-context",
        help="Owned probe's previously generated private context path, for a fresh-process reuse check",
    )
    parser.add_argument(
        "--context-sha", help="Expected SHA256 from the previous pulled context receipt"
    )
    args = parser.parse_args()
    if bool(args.load_context) != bool(args.context_sha):
        parser.error("Pair --load-context with --context-sha")
    if args.output.exists():
        parser.error("Refusing to overwrite an earlier run")
    fixture = json.loads((args.fixture / "manifest.json").read_text())
    files = ["encoder.onnx", "features.f32", "expected.f32"]
    if "validFrames" in fixture:
        files.append("original-features.f32")
    for name in fixture.get("externalFiles", []):
        if Path(name).name != name or Path(name).suffix not in (
            ".bin",
            ".onnx",
            ".f32",
        ):
            parser.error("Use relative fixture filenames")
        files.append(name)
    for name in files:
        if fixture["files"][name] != digest(args.fixture / name):
            parser.error(f"Fixture checksum mismatch for {name}")
    if (args.fixture / "features.f32").stat().st_size != fixture["frames"] * 320 * 4:
        parser.error("Unexpected feature tensor length")

    with device_session(args.serial) as prefix:
        run_probe(args, prefix, fixture, files)


def run_probe(args, prefix, fixture, files):
    def adb(*arguments, **kwargs):
        return subprocess.run(
            [*prefix, *arguments], check=True, stdout=subprocess.PIPE, **kwargs
        ).stdout

    def shell(*arguments):
        return adb("shell", shlex.join(arguments)).decode().strip()

    def state():
        return {
            "originalPackagePath": shell(
                "pm", "path", "org.furrysoftwarefoundation.fumokeyboard"
            ),
            "secure": {
                key: shell("settings", "get", "secure", key)
                for key in (
                    "default_input_method",
                    "enabled_input_methods",
                    "selected_input_method_subtype",
                )
            },
        }

    if not shell("run-as", PACKAGE, "pwd").endswith("/" + PACKAGE):
        raise RuntimeError("Unexpected probe package directory")
    before = state()
    args.output.mkdir(parents=True)
    (args.output / "before.json").write_text(json.dumps(before, indent=2) + "\n")
    try:
        shell("run-as", PACKAGE, "mkdir", "-p", REMOTE)
        for name in [*files, "manifest.json"]:
            source = args.fixture / name
            with source.open("rb") as stream:
                adb(
                    "shell",
                    "-T",
                    shlex.join(["run-as", PACKAGE, "dd", "of=" + REMOTE + "/" + name]),
                    stdin=stream,
                    stderr=subprocess.PIPE,
                )
            remote_hash = shell(
                "run-as", PACKAGE, "sha256sum", REMOTE + "/" + name
            ).split()[0]
            if remote_hash != digest(source):
                raise RuntimeError(f"Incomplete remote transfer of {name}")
        method = (
            "alignedBucketCpuDomainPreservesOriginalEncoder"
            if args.cpu_sweep
            else "sameWeightExactShapeOnnxExecutesOnHtp"
        )
        command = ["am", "instrument", "-w", "-r", "-e", "class", TEST + "#" + method]
        if args.fp16 is not None:
            command += ["-e", "qnnFp16", args.fp16]
        if args.cpu_ops:
            command += ["-e", "qnnCpuOps", args.cpu_ops]
        if args.context_cache:
            command += ["-e", "qnnContextCache", "true"]
        if args.load_context:
            command += [
                "-e",
                "qnnLoadContext",
                args.load_context,
                "-e",
                "qnnContextSha256",
                args.context_sha,
            ]
        previous_runs = set(shell("run-as", PACKAGE, "ls", "-1", REMOTE).splitlines())
        text = shell(
            *command, PACKAGE + ".test/androidx.test.runner.AndroidJUnitRunner"
        )
        (args.output / "test.txt").write_text(text + "\n")
        latest = shell(
            "run-as", PACKAGE, "sh", "-c", f"ls -td {REMOTE}/run-* | head -1"
        )
        name = Path(latest).name
        if (
            not (name.startswith("run-") and name[4:].isdigit())
            or name in previous_runs
        ):
            raise RuntimeError("No fresh diagnostic report, see test.txt")
        archive = adb(
            "shell", "-T", "run-as", PACKAGE, "tar", "-cf", "-", "-C", REMOTE, name
        )
        with tarfile.open(fileobj=io.BytesIO(archive)) as stream:
            stream.extractall(args.output, filter="data")
        hashes = {
            str(path.relative_to(args.output)): digest(path)
            for path in sorted(args.output.rglob("*"))
            if path.is_file()
        }
        (args.output / "sha256.json").write_text(json.dumps(hashes, indent=2) + "\n")
        if "OK (1 test)" not in text:
            raise RuntimeError("Probe instrumentation failed, see test.txt")
        report = json.loads((args.output / name / "result.json").read_text())
        validate_report(report, fixture, args.output / name, args.cpu_sweep)
        print(json.dumps(report, indent=2))
    finally:
        after = state()
        (args.output / "after.json").write_text(json.dumps(after, indent=2) + "\n")
        if after != before:
            raise RuntimeError("Original package or keyboard state changed")


def validate_report(report, fixture, directory, cpu_sweep):
    if cpu_sweep:
        if not report["cpuSweepPassed"] or not (
            len(report["cases"]) == report["expectedCases"] > 0
        ):
            raise ValueError("Incomplete or failed CPU sweep")
        return

    files = fixture["files"]
    expected = {
        "featuresSha256": files["features.f32"],
        "originalFeaturesSha256": files.get(
            "original-features.f32", files["features.f32"]
        ),
        "modelSha256": files["encoder.onnx"],
    }
    for key, checksum in expected.items():
        if report[key] != checksum:
            raise ValueError(f"Unexpected {key} in encoder report")
    frames = fixture.get("validFrames", fixture["frames"])
    sizes = {"cpu-output.f32": frames, "qnn-output.f32": frames}
    if "validFrames" in fixture:
        sizes["qnn-full-output.f32"] = fixture["frames"]
    for name, count in sizes.items():
        if (directory / name).stat().st_size != count * 320 * 4:
            raise ValueError(f"Unexpected frame count in {name}")


if __name__ == "__main__":
    main()
