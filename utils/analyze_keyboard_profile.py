#!/usr/bin/env python3
"""Summarize actual EGL presentation and native frame CPU durations.

Pass an official trace_processor launcher/binary. Uses the measured edit window,
not startup/idle gaps; reports missing timestamp coverage instead of assuming FPS.
"""

import argparse
import csv
import io
import json
import pathlib
import re
import subprocess
import sys

STARTUP_PHASES = [
    "FumoRenderLibrary",
    "FumoSurfaceCreate",
    "FumoEngineCreate",
    "FumoAudioInit",
    "FumoRenderBindings",
    "FumoRenderDlopen",
    "FumoRenderRegistration",
    "FumoNativeSceneNew",
    "FumoNativeObserve",
    "FumoNativeGeometry",
    "FumoPainterCreate",
    "FumoIcuInit",
    "FumoFontManager",
    "FumoFontMatch",
    "FumoRippleShaderCompile",
    "FumoGpuCreate",
    "FumoEglDisplay",
    "FumoEglContext",
    "FumoEglWindow",
    "FumoSkiaContext",
]

SQL = """SELECT 'clock' kind, ts, clock_name name, clock_value value, 0 track, 0 pid
FROM clock_snapshot WHERE clock_name='MONOTONIC'
UNION ALL SELECT 'slice', s.ts, s.name, s.dur, s.track_id, coalesce(p.pid,0) FROM slice s
LEFT JOIN thread_track tt ON tt.id=s.track_id LEFT JOIN thread th ON th.utid=tt.utid
LEFT JOIN process p ON p.upid=th.upid
WHERE (s.name IN ('FumoRustFrame','FumoPaint','FumoSkiaSubmit','FumoEglSwap','FumoRenderLibrary','FumoSurfaceCreate','FumoEngineCreate','FumoEngineProcess','FumoEditorApply','FumoNeuralSwipe','FumoNeuralModelInit','FumoAudioInit','FumoRenderBindings','FumoNativeSceneNew','FumoNativeObserve','FumoNativeGeometry') OR s.name LIKE 'FumoUniffi.%' OR s.name LIKE 'serviceCreate:%FumoInputMethodService%') AND s.dur>=0
UNION ALL SELECT 'counter', c.ts, t.name, c.value, c.track_id, coalesce(p.pid,0) FROM counter c
JOIN counter_track t ON c.track_id=t.id LEFT JOIN process_counter_track pt ON pt.id=c.track_id
LEFT JOIN process p ON p.upid=pt.upid WHERE t.name GLOB 'FumoEgl*'
ORDER BY ts"""
SQL = SQL.replace(
    "'FumoNativeGeometry')",
    "'FumoNativeGeometry',"
    + ",".join(repr(name) for name in STARTUP_PHASES if name not in SQL)
    + ")",
)


def stats(values):
    if not values:
        return {"count": 0}
    values = sorted(values)

    def percentile(p):
        index = (len(values) - 1) * p
        a = int(index)
        return values[a] + (values[min(a + 1, len(values) - 1)] - values[a]) * (
            index - a
        )

    return {
        "count": len(values),
        "p50Ms": percentile(0.5) / 1e6,
        "p95Ms": percentile(0.95) / 1e6,
        "p99Ms": percentile(0.99) / 1e6,
        "maxMs": values[-1] / 1e6,
    }


def counter_frames(rows):
    """Pair serialized resolved-frame records; reject incomplete trace evidence."""
    columns = {
        "present": "FumoEglPresentNs",
        "lateness": "FumoEglExpectedToPresentNs",
        "id": "FumoEglFrameId",
    }
    identity = {
        "surface": "FumoEglSurfaceId",
        "profileHash": "FumoEglProfileHash",
        "layoutInstance": "FumoEglLayoutInstance",
        "keyboard": "FumoEglKeyboard",
    }
    names = {row["name"] for row in rows if row["kind"] == "counter"}
    if columns["present"] not in names:
        return None
    if any(name in names for name in identity.values()):
        columns.update(identity)
    if "FumoEglSubmitToPresentNs" in names:
        columns["submitLatency"] = "FumoEglSubmitToPresentNs"
    values = {
        key: [row for row in rows if row["kind"] == "counter" and row["name"] == name]
        for key, name in columns.items()
    }
    present = values["present"]
    for key, column in values.items():
        if len(column) != len(present) or any(
            abs(int(a["ts"]) - int(b["ts"])) > 1_000_000 or a.get("pid") != b.get("pid")
            for a, b in zip(present, column)
        ):
            raise ValueError(
                f"Incomplete or unpaired actual presentation evidence: {columns[key]}"
            )
    frames = []
    for i in range(len(present)):
        frame = {key: int(float(column[i]["value"])) for key, column in values.items()}
        frame["expected"] = frame["present"] - frame.pop("lateness")
        if "submitLatency" in frame:
            frame["submitted"] = frame["present"] - frame.pop("submitLatency")
        if "pid" in present[i]:
            frame["pid"] = int(present[i]["pid"])
        frame.setdefault("surface", "legacy-counter")
        frames.append(frame)
    return frames


def presentation_intervals(frames):
    ordered = sorted(frames, key=lambda f: (f.get("pid", 0), f["surface"], f["id"]))
    intervals = []
    for a, b in zip(ordered, ordered[1:]):
        if (a.get("pid", 0), a["surface"]) != (b.get("pid", 0), b["surface"]):
            continue
        interval = b["present"] - a["present"]
        if a["id"] == b["id"] or interval <= 0:
            raise ValueError(
                "Duplicate or non-monotonic presentation evidence in one surface incarnation"
            )
        intervals.append(interval)
    return intervals


def startup_summary(samples, rows, offset, frames):
    """Keep cold, resident show, native presentation and IME animation distinct."""
    services = [
        row
        for row in rows
        if row["kind"] == "slice" and row["name"].startswith("serviceCreate:")
    ]
    results = []
    cold_pid = next(
        (
            int(sample["imePid"])
            for sample in samples
            if sample["cohort"] in ("cold_process", "cold_method_activation")
        ),
        None,
    )
    for index, sample in enumerate(samples):
        request = int(sample["showRequestNs"])
        pid = int(sample["imePid"])
        profile = int(sample["profileHash"])
        activation = int(sample.get("activationRequestNs") or 0)
        fence = max(
            int(sample[name])
            for name in [
                "animationEndNs",
                "noAnimationSettledNs",
                "firstKeysObservedNs",
            ]
        )
        limit = (
            int(samples[index + 1]["showRequestNs"])
            if index + 1 < len(samples)
            else fence + 1_000_000_000
        )
        matching = [
            frame
            for frame in frames
            if frame.get("pid") == pid
            and frame.get("keyboard") == 1
            and frame.get("profileHash") == profile
            and request <= frame.get("submitted", 0) < limit
            and request <= frame["present"] < limit
        ]
        first = min(matching, key=lambda frame: frame["present"]) if matching else None
        errors = []
        if first is None:
            errors.append(
                "No actual presentation of the requested profile submitted after this show request"
            )
        created = [row for row in services if int(row.get("pid", 0)) == pid]
        if sample["cohort"] in ("cold_process", "cold_method_activation"):
            cold_origin = (
                activation if sample["cohort"] == "cold_method_activation" else request
            )
            if not cold_origin:
                errors.append("Cold method activation timestamp is missing")
            if not created:
                errors.append("Cold process service creation is missing from the trace")
            elif min(int(row["ts"]) - offset for row in created) < cold_origin:
                errors.append(
                    "IME was prebound before the cold activation/show request"
                )
        elif pid != cold_pid:
            errors.append("Resident cohort restarted the IME process")
        animation = int(sample["animationEndNs"])
        no_animation = int(sample["noAnimationSettledNs"])
        if bool(animation) == bool(no_animation):
            errors.append("Expected exactly one animation-end or no-animation fence")

        def elapsed(name):
            value = int(sample[name])
            return (value - request) / 1e6 if value else None

        result = {
            "cohort": sample["cohort"],
            "requestId": int(sample["requestId"]),
            "imePid": pid,
            "profileId": sample["profileId"],
            "profileHash": profile,
            "valid": not errors,
            "validationErrors": errors,
            "requestToFirstPresentationMs": (first["present"] - request) / 1e6
            if first
            else None,
            "activationToFirstPresentationMs": (first["present"] - activation) / 1e6
            if first and activation
            else None,
            "requestToFirstInsetsMs": elapsed("firstInsetsNs"),
            "requestToAnimationStartMs": elapsed("animationStartNs"),
            "requestToAnimationEndMs": elapsed("animationEndNs"),
            "requestToNoAnimationSettledMs": elapsed("noAnimationSettledNs"),
            "requestToKeysObservedMs": elapsed("firstKeysObservedNs"),
            "firstPresentation": first,
        }
        results.append(result)
    return {
        "workload": "STARTUP",
        "allCohortsValid": all(result["valid"] for result in results),
        "cohorts": results,
        "startupPhases": [
            {
                "name": row["name"],
                "pid": int(row.get("pid", 0)),
                "track": int(row["track"]),
                "startMonotonicNs": int(row["ts"]) - offset,
                "durationMs": int(row["value"]) / 1e6,
            }
            for row in rows
            if row["kind"] == "slice"
            and (row["name"] in STARTUP_PHASES or row["name"].startswith("FumoUniffi."))
        ],
        "method": "Actual EGL presentation is matched by process, physical surface incarnation, requested profile and post-show submission. AX validation occurs after animation settlement. Cold method activation includes the preceding IME-selection transaction; service creation must follow its timestamp. Explicit show timing is separate. Animation-end is the editor callback, independent of the no-animation fence.",
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=pathlib.Path)
    p.add_argument("--processor", required=True, type=pathlib.Path)
    args = p.parse_args()
    directory = args.directory
    edits = list(csv.DictReader((directory / "samples.csv").read_text().splitlines()))
    if not edits:
        raise SystemExit("No measured edits")
    # Driver CSV headers are stable; reject an unknown schema explicitly.
    startup_workload = "cohort" in edits[0]
    start = int(edits[0]["showRequestNs" if startup_workload else "downNs"])
    end = (
        max(
            int(edits[-1][name])
            for name in [
                "animationEndNs",
                "noAnimationSettledNs",
                "firstKeysObservedNs",
            ]
        )
        if startup_workload
        else int(edits[-1]["changedNs"])
    ) + 300_000_000
    processor = (
        [str(args.processor)]
        if args.processor.suffix != ".py"
        and args.processor.name != "fumo-trace-processor"
        else [sys.executable, str(args.processor)]
    )
    result = subprocess.run(
        processor
        + [
            "query",
            str(directory / "native.trace"),
            SQL,
            "--no-agent",
            "--format",
            "csv",
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    (directory / "native-metrics.csv").write_text(result.stdout)
    rows = list(csv.DictReader(io.StringIO(result.stdout)))
    clocks = [
        int(row["ts"]) - int(row["value"]) for row in rows if row["kind"] == "clock"
    ]
    if not clocks:
        raise SystemExit("Missing MONOTONIC clock snapshot")
    offset = sorted(clocks)[len(clocks) // 2]
    phases = {}
    for name in ["FumoRustFrame", "FumoPaint", "FumoSkiaSubmit", "FumoEglSwap"]:
        phases[name] = stats(
            [
                int(row["value"])
                for row in rows
                if row["kind"] == "slice"
                and row["name"] == name
                and start <= int(row["ts"]) - offset <= end
            ]
        )
    pattern = re.compile(
        r"frame surface=(\S+) id=(\d+) expected_ns=(\d+) submitted_ns=(\d+) present_ns=(\d+) rendering_ns=(-?\d+) latch_ns=(-?\d+)"
    )
    frames = [
        dict(
            zip(
                [
                    "surface",
                    "id",
                    "expected",
                    "submitted",
                    "present",
                    "rendering",
                    "latch",
                ],
                [m[0]] + list(map(int, m[1:])),
            )
        )
        for m in pattern.findall((directory / "egl-frames.txt").read_text())
    ]
    source = "EGL raw frame IDs"
    # Perfetto receives individual samples during the run. A burst of hundreds
    # of logcat records on detach may be rate-limited by logd, so prefer counters.
    counters = counter_frames(rows)
    if counters is not None:
        frames = counters
        source = "EGL Perfetto presentation counters"
    all_frames = frames
    if startup_workload:
        summary = startup_summary(edits, rows, offset, frames)
        (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(json.dumps(summary, indent=2))
        if not summary["allCohortsValid"]:
            raise SystemExit(
                "Startup evidence validation failed; inspect per-cohort reasons"
            )
        return
    frames = [f for f in frames if f.get("keyboard", 1)]
    frames = [f for f in frames if start <= f["expected"] <= end]
    intervals = presentation_intervals(frames)
    services = [
        row
        for row in rows
        if row["kind"] == "slice" and row["name"].startswith("serviceCreate:")
    ]
    all_present = [frame["present"] for frame in all_frames if frame.get("keyboard", 1)]
    startup = [
        {
            "serviceCreateMs": int(row["value"]) / 1e6,
            "createToFirstPresentationMs": (
                min(p for p in all_present if p >= int(row["ts"]) - offset)
                - (int(row["ts"]) - offset)
            )
            / 1e6,
        }
        for row in services
        if any(p >= int(row["ts"]) - offset for p in all_present)
    ]
    input_phases = {
        name: stats(
            [
                int(row["value"])
                for row in rows
                if row["kind"] == "slice"
                and row["name"] == name
                and start <= int(row["ts"]) - offset <= end
            ]
        )
        for name in [
            "FumoEngineProcess",
            "FumoEditorApply",
            "FumoNeuralSwipe",
            "FumoNeuralModelInit",
        ]
    }
    service_origin = min((int(row["ts"]) for row in services), default=0)
    startup_phases = [
        {
            "name": row["name"],
            "ms": int(row["value"]) / 1e6,
            "track": int(row["track"]),
            "startTraceNs": int(row["ts"]),
            "endTraceNs": int(row["ts"]) + int(row["value"]),
            "startFromFirstServiceCreateMs": (int(row["ts"]) - service_origin) / 1e6
            if service_origin
            else None,
        }
        for row in rows
        if row["kind"] == "slice"
        and (row["name"] in STARTUP_PHASES or row["name"].startswith("FumoUniffi."))
    ]
    summary = {
        "startup": startup,
        "startupScope": "Cold service creation to first reported native presentation; warm show and animation completion require separate measurements.",
        "startupPhases": startup_phases,
        "inputPhases": input_phases,
        "window": {
            "firstDownMonotonicNs": start,
            "endMonotonicNs": end,
            "edits": len(edits),
        },
        "nativePhases": phases,
        "presentationSource": source,
        "actualPresentationIntervals": stats(intervals),
        "actualPresentationLateness": stats(
            [f["present"] - f["expected"] for f in frames]
        ),
        "intervalsOver25ms": sum(d > 25_000_000 for d in intervals),
        "rawPresentationSamples": len(frames),
        "coverageNotes": "Intervals include every consecutive reported presentation in the sustained-typing edit window. Missing/invalid timestamps and submitted-frame coverage must also be reviewed in egl-frames.txt.",
    }
    if not frames:
        raise SystemExit(
            "No actual surface presentation samples in measured edit window"
        )
    (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
