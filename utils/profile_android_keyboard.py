#!/usr/bin/env python3
"""Capture native CPU/GPU presentation evidence around the independent typing driver.

Requires the debug app, app test and keyboard-benchmark test APKs already built.
No device log clearing, model deletion, fixed clocks or thermal overrides.
"""

import re
import shlex
import subprocess
import time
import uuid
from contextlib import redirect_stdout

from android_tools import device_session
from benchmark_android import parse_args, run_benchmark


def main():
    args, profile_id = parse_args(__doc__, require_output=True)
    with device_session(args.device) as adb:
        profile(args, profile_id, adb)


def profile(args, profile_id, adb):
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)

    def shell(*parts, check=True):
        return subprocess.run(
            adb + ["shell", shlex.join(map(str, parts))],
            text=True,
            capture_output=True,
            check=check,
        ).stdout

    previous = shell("getprop", "debug.fumo.egl_timestamps").strip()
    config = """buffers { size_kb: 65536 fill_policy: RING_BUFFER }
    duration_ms: 120000
    data_sources { config { name: "linux.ftrace" ftrace_config {
      ftrace_events: "sched/sched_switch" ftrace_events: "sched/sched_waking"
      ftrace_events: "power/cpu_frequency" ftrace_events: "power/cpu_idle"
      atrace_categories: "gfx" atrace_categories: "view" atrace_categories: "input"
      atrace_categories: "wm" atrace_categories: "am" atrace_categories: "binder_driver"
      atrace_apps: "org.furrysoftwarefoundation.fumokeyboard"
      atrace_apps: "org.furrysoftwarefoundation.fumokeyboard.test"
      atrace_apps: "org.furrysoftwarefoundation.fumokeyboard.benchmark.test"
    } } }
    data_sources { config { name: "android.surfaceflinger.frametimeline" } }
    data_sources { config { name: "linux.process_stats" process_stats_config { scan_all_processes_on_start: true } } }
    """
    remote = f"/data/misc/perfetto-traces/fumo-{uuid.uuid4().hex}.trace"
    (output / "config.pbtxt").write_text(config)
    before = shell("dumpsys", "thermalservice") + "\n" + shell("dumpsys", "battery")
    (output / "thermal-before.txt").write_text(before)
    log_file = (output / "egl-frames.txt").open("w")
    logger = None
    perfetto = None
    try:
        shell("setprop", "debug.fumo.egl_timestamps", "log")
        logger = subprocess.Popen(
            adb
            + ["logcat", "-T", "1", "-v", "threadtime", "-s", "FumoEglFrames:I", "*:S"],
            stdout=log_file,
            stderr=subprocess.STDOUT,
        )
        started = subprocess.run(
            adb
            + [
                "shell",
                "perfetto",
                "--background-wait",
                "--txt",
                "-c",
                "-",
                "-o",
                remote,
            ],
            input=config,
            text=True,
            capture_output=True,
            check=True,
        )
        (output / "perfetto-start.txt").write_text(started.stdout + started.stderr)
        perfetto = re.search(r"^\s*(\d+)\s*$", started.stdout, re.M).group(1)
        driver_log = output / "driver-log.txt"
        with driver_log.open("w") as log, redirect_stdout(log):
            run_benchmark(args, profile_id, adb)
        print(driver_log.read_text(), flush=True)
    finally:
        try:
            if perfetto:
                shell("kill", "-TERM", perfetto, check=False)
                time.sleep(0.5)
                try:
                    subprocess.run(
                        adb + ["pull", remote, str(output / "native.trace")], check=True
                    )
                finally:
                    shell("rm", "-f", remote)
        finally:
            try:
                if logger:
                    logger.terminate()
                    logger.wait(timeout=10)
            finally:
                log_file.close()
                shell("setprop", "debug.fumo.egl_timestamps", previous)
        (output / "thermal-after.txt").write_text(
            shell("dumpsys", "thermalservice") + "\n" + shell("dumpsys", "battery")
        )


if __name__ == "__main__":
    main()
