#!/usr/bin/env python3
"""Compare original-SDK capture/replay without normalizing the raw transcript.

Word/character distances are baseline-relative disagreement, NOT ground-truth
WER/CER. Random line IDs and instrumented Linux latencies are retained in source
manifests but deliberately excluded from transcript equality.
"""

import argparse
import hashlib
import json
from pathlib import Path


def distance(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        previous, row = row, [i]
        for j, y in enumerate(b, 1):
            row.append(min(row[-1] + 1, previous[j] + 1, previous[j - 1] + (x != y)))
    return row[-1]


def compare(baseline_path, replay_path):
    baseline = json.loads(baseline_path.read_text())
    replay = json.loads(replay_path.read_text())
    if len(baseline["windows"]) != len(replay["windows"]):
        raise ValueError("Encoder invocation counts differ")
    for a, b in zip(baseline["windows"], replay["windows"]):
        for key in ["index", "N", "inputSha256", "encoderModelSha256"]:
            if a[key] != b[key]:
                raise ValueError(f"Encoder window identity mismatch: {key}")
        if b["mode"] == "strict_recorded_tensor_replay":
            actual = hashlib.sha256(
                Path(b["replayOutputFile"]).read_bytes()
            ).hexdigest()
            if actual != b["replayOutputSha256"]:
                raise ValueError("Recorded output changed after replay")
    a, b = baseline["final_texts"], replay["final_texts"]
    at, bt = "\n".join(a), "\n".join(b)
    partial_differences = []
    if len(baseline["snapshots"]) != len(replay["snapshots"]):
        raise ValueError("Transcript poll counts differ")
    for index, (before, after) in enumerate(
        zip(baseline["snapshots"], replay["snapshots"])
    ):
        before_text = [line["text"] for line in before["lines"]]
        after_text = [line["text"] for line in after["lines"]]
        if before_text != after_text:
            partial_differences.append(
                {"poll": index, "baseline": before_text, "replay": after_text}
            )
    return {
        "baseline": str(baseline_path.resolve()),
        "replay": str(replay_path.resolve()),
        "raw_utf8_lines_equal": a == b,
        "baseline_texts": a,
        "replay_texts": b,
        "baseline_relative_word_edits": distance(at.split(), bt.split()),
        "baseline_word_count": len(at.split()),
        "baseline_relative_character_edits": distance(at, bt),
        "baseline_character_count": len(at),
        "ground_truth_accuracy": "Not measured; baseline-relative disagreement only",
        "poll_count": len(baseline["snapshots"]),
        "partial_text_differences": partial_differences,
        "windows": [
            {
                "index": x["index"],
                "N": x["N"],
                "mode": x["mode"],
                "inputSha256": x["inputSha256"],
                "replayed_sha_equals_original_cpu": x.get("replayOutputSha256")
                == x["cpuOutputSha256"],
            }
            for x in replay["windows"]
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("replay", type=Path)
    args = parser.parse_args()
    print(json.dumps(compare(args.baseline, args.replay), indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
