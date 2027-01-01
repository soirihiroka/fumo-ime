#!/usr/bin/env python3
"""Prepare a participant-disjoint MIT How-We-Swipe OOD slice without model hints.

Primary data: https://osf.io/sj67f/ (MIT, authors2021). The released canvas has
three letter rows and a0.7-row dummy footer; point geometry is transformed into
the actual letter box. No recognition/error flag or lexicon-membership filter is
used to select trials. First structurally valid complete attempt perpromptword.
"""

import argparse
import collections
import hashlib
import io
import json
import math
import pathlib
import zipfile
from common import invalid_reason

SALT = "fumo-howweswipe-v1"


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def geometry(width, height):
    pitch_x = width / 10.0
    pitch_y = height / 3.7
    letter_height = 3 * pitch_y
    keys = []
    for row, (letters, offset) in enumerate(
        [("qwertyuiop", 0.0), ("asdfghjkl", 0.5), ("zxcvbnm", 1.5)]
    ):
        for col, char in enumerate(letters):
            keys.append(
                {
                    "letter": char,
                    "cx": ((col + offset + 0.5) * pitch_x + 0.5) / width,
                    "cy": ((row + 0.5) * pitch_y + 0.5) / letter_height,
                    "rx": (pitch_x - 1) / (2 * width),
                    "ry": (pitch_y - 1) / (2 * letter_height),
                }
            )
    return letter_height, sorted(keys, key=lambda key: key["letter"])


def trials(archive, member, uid, stats):
    current = None
    seen = set()
    trial_index = 0
    result = []
    with archive.open(member) as data:
        for line in io.TextIOWrapper(data, encoding="utf-8", errors="replace"):
            fields = line.split()
            if len(fields) < 11 or fields[4] not in {
                "touchstart",
                "touchmove",
                "touchend",
            }:
                continue
            # Some browser-translated prompts contain spaces. The first ten
            # columns are fixed and numeric0/1 error flags trail the full word.
            tail = list(fields[10:])
            error_flags = []
            while tail and tail[-1] in {"0", "1"}:
                error_flags.append(tail.pop())
            word = " ".join(tail)
            try:
                sentence, time, width, height, event, x, y = (
                    fields[0],
                    int(fields[1]),
                    float(fields[2]),
                    float(fields[3]),
                    fields[4],
                    float(fields[5]),
                    float(fields[6]),
                )
            except ValueError:
                stats["malformed_lines"] += 1
                continue
            if event == "touchstart":
                trial_index += 1
                current = {
                    "sentence": sentence,
                    "word": word,
                    "width": width,
                    "height": height,
                    "points": [],
                    "index": trial_index,
                }
            if current is None:
                stats["orphan_events"] += 1
                continue
            if (word, sentence, width, height) != (
                current["word"],
                current["sentence"],
                current["width"],
                current["height"],
            ):
                current = None
                stats["changed_during_trial"] += 1
                continue
            current["points"].append({"t": time, "x": x, "y": y})
            if event != "touchend":
                continue
            trial = current
            current = None
            stats["completed_trials"] += 1
            if (
                width <= 10
                or height <= 10
                or not all(
                    math.isfinite(p[k])
                    for p in trial["points"]
                    for k in ["t", "x", "y"]
                )
            ):
                stats["invalid_geometry"] += 1
                continue
            letter_height, keys = geometry(width, height)
            points = [
                {"t": p["t"], "x": p["x"] / width, "y": p["y"] / letter_height}
                for p in trial["points"]
            ]
            points.sort(key=lambda p: p["t"])
            row = {
                "id": f"{uid}:{trial['index']}",
                "session": "hws:" + uid,
                "participant": uid,
                "word": word,
                "sentence": sentence.replace("_", " "),
                "canvas_width": width,
                "canvas_height": letter_height,
                "key_geometry": keys,
                "data": points,
                "distance": 0,
                "source_dataset": "How-We-Swipe",
                "source_trial": trial["index"],
                "source_canvas_height": height,
                "source_error_flag": error_flags[-1] if error_flags else None,
                "source_points": len(points),
            }
            reason = invalid_reason(row)
            if reason:
                stats["invalid_" + reason] += 1
                continue
            pair = (sentence, word)
            if pair in seen:
                stats["later_attempts_ignored"] += 1
                continue
            seen.add(pair)
            compact = []
            for point in points:
                if len(compact) == 256:
                    compact = compact[::2]
                compact.append(point)
            row["data"] = compact
            row["compacted"] = len(compact) != len(points)
            result.append(row)
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--archive", required=True, type=pathlib.Path)
    p.add_argument("--output", required=True, type=pathlib.Path)
    p.add_argument("--limit", type=int, default=2000)
    p.add_argument("--per-participant", type=int, default=20)
    a = p.parse_args()
    stats = collections.Counter()
    with zipfile.ZipFile(a.archive) as archive:
        members = {
            pathlib.PurePosixPath(name).stem: name
            for name in archive.namelist()
            if name.startswith("swipelogs/") and name.endswith(".log")
        }
        split = {"train": [], "validation": [], "test": []}
        for uid in members:
            bucket = int(digest(SALT + "\0" + uid), 16) % 100
            split[
                "train" if bucket < 80 else "validation" if bucket < 90 else "test"
            ].append(uid)
        candidates = {}
        for uid in sorted(split["test"], key=lambda u: digest(SALT + "\0" + u)):
            rows = trials(archive, members[uid], uid, stats)
            rows.sort(key=lambda r: digest(SALT + "\0" + r["id"]))
            if rows:
                candidates[uid] = rows[: a.per_participant]
    selected = []
    for turn in range(a.per_participant):
        for uid, rows in candidates.items():
            if turn < len(rows) and len(selected) < a.limit:
                selected.append(rows[turn])
    a.output.parent.mkdir(parents=True, exist_ok=True)
    with a.output.open("w") as out:
        for row in selected:
            out.write(json.dumps(row, separators=(",", ":")) + "\n")
    manifest = {
        "dataset": "How-We-Swipe",
        "license": "MIT",
        "license_metadata_url": "https://api.osf.io/v2/nodes/sj67f/",
        "archive_sha256": hashlib.sha256(a.archive.read_bytes()).hexdigest(),
        "output_sha256": hashlib.sha256(a.output.read_bytes()).hexdigest(),
        "split_salt": SALT,
        "assignment": "sha256(salt+NUL+participant)%100:train<80,validation80..89,test90..99",
        "participant_counts": {k: len(v) for k, v in split.items()},
        "participants": split,
        "selected_participants": len({r["participant"] for r in selected}),
        "rows": len(selected),
        "selection": "round-robin atmost20hashordered firststructurallyvalidcompleted attempts perparticipant(sentence,target); no is_err, dictionary, or model filter",
        "geometry": "letterHeight=sourceCanvasHeight*3/3.7; fixed1px keymargins; points normalized bywidth/letterHeight, per-row keyrects; originalfooterpointsexceedingletterarea retained",
        "geometry_uncertainty": "released canvas height was integer-truncated; reconstructed pitchmaydiffer byless0.28CSSpx fromoriginal",
        "runtime_compacted": sum(r["compacted"] for r in selected),
        "source_error_flags": dict(
            collections.Counter(str(r["source_error_flag"]) for r in selected)
        ),
        "structural_stats": dict(stats),
        "code_sha256": hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest(),
    }
    a.output.with_suffix(".manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n"
    )
    print(
        json.dumps({k: v for k, v in manifest.items() if k != "participants"}, indent=2)
    )


if __name__ == "__main__":
    main()
