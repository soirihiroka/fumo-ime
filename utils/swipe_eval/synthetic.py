#!/usr/bin/env python3
"""Reproducible geometry-conditioned synthetic gestures (not accuracy evidence).

Only explicitly attributed MIT/Apache/public-domain corpora are accepted. Layouts
come from ime-layout's export_gesture_layout example, never a hand-drawn QWERTY.
Records distinguish semantic text/reading, actual visited code/keyIDs, and full
repeat-preserving labels so language-specific CTC/transducers can use them.
"""

import argparse
import bisect
import collections
import gzip
import hashlib
import json
import math
import pathlib
import random
import unicodedata

LICENSES = {
    "MIT",
    "Apache-2.0",
    "CC0-1.0",
    "Unlicense",
    "Public-Domain",
    "BSD-3-Clause",
}


def stable_seed(*parts):
    return int.from_bytes(
        hashlib.sha256("\0".join(map(str, parts)).encode()).digest()[:16], "little"
    )


def split_for(locale, scheme, codes):
    bucket = stable_seed("fumo-synthetic-word-v1", locale, scheme, codes) % 100
    return "train" if bucket < 80 else "validation" if bucket < 90 else "test"


def lower_codes(text, locale):
    if locale.lower().startswith("tr"):
        text = text.replace("I", "ı").replace("İ", "i")
    return unicodedata.normalize("NFC", text.lower())


def physical_keys(layout):
    return [
        key
        for key in layout["keys"]
        if isinstance(key.get("code"), str) and len(key["code"]) == 1
    ]


def key_map(layout):
    result = {}
    for key in physical_keys(layout):
        result.setdefault(key["code"], key)
    return result


def map_codes(codes, layout):
    keys = key_map(layout)
    result = []
    # A shifted native export keeps its actual printed/action code. Match the
    # locale-folded spelling to that key without pretending it is another key.
    folded = {lower_codes(code, layout["locale"]): code for code in keys}
    for char in lower_codes(codes, layout["locale"]):
        if char in keys:
            result.append(char)
            continue
        if char in folded:
            result.append(folded[char])
            continue
        base = unicodedata.normalize("NFD", char)[0]
        if base in keys:
            result.append(base)
        elif base in folded:
            result.append(folded[base])
        elif char in "'’":
            continue  # optional reading separator; semantic text stays intact
        else:
            return None
    return result


def minimum_jerk(t):
    return t * t * t * (10.0 + t * (-15.0 + 6.0 * t))


def bezier(a, b, c, d, t):
    v = 1 - t
    return (
        v * v * v * a[0]
        + 3 * v * v * t * b[0]
        + 3 * v * t * t * c[0]
        + t * t * t * d[0],
        v * v * v * a[1]
        + 3 * v * v * t * b[1]
        + 3 * v * t * t * c[1]
        + t * t * t * d[1],
    )


def center(key):
    return ((key["left"] + key["right"]) / 2, (key["top"] + key["bottom"]) / 2)


def distance(a, b):
    return math.hypot(a[0] - b[0], a[1] - b[1])


def generate(layout, entry, seed, writer, omit_apostrophe=0.8):
    codes = map_codes(entry["codes"], layout)
    if not codes:
        raise ValueError("unrepresentable code sequence")
    split = split_for(
        layout["locale"],
        layout["input_scheme"],
        lower_codes("".join(codes), layout["locale"]),
    )
    fingerprint = (
        layout.get("_fingerprint")
        or hashlib.sha256(
            json.dumps(layout, sort_keys=True, separators=(",", ":")).encode()
        ).hexdigest()
    )
    rng = random.Random(stable_seed(seed, fingerprint, entry["codes"], writer))
    # Synthetic writer cohorts are disjoint across partitions, in addition to
    # grouping identical code strings. These are NOT real participant splits.
    writer_rng = random.Random(stable_seed(seed, "writer", split, writer % 32))
    keys = key_map(layout)
    visited = [c for c in codes if c not in "'’" or rng.random() >= omit_apostrophe]
    if not visited:
        raise ValueError("empty visited sequence")
    # Split tablet layouts may duplicate a code on both physical halves. A
    # writer chooses a consistent hand, while the dataset covers BOTH centers.
    hand = writer_rng.choice(["left", "right"])
    selected = [
        sorted(
            (key for key in physical_keys(layout) if key["code"] == c),
            key=lambda key: center(key)[0],
        )[0 if hand == "left" else -1]
        for c in visited
    ]
    points = [center(key) for key in selected]
    key_width = min(key["right"] - key["left"] for key in keys.values())
    key_height = min(key["bottom"] - key["top"] for key in keys.values())
    rate = writer_rng.choice([60.0, 90.0, 120.0])
    pace = writer_rng.lognormvariate(math.log(1.0), 0.22)
    thumb = (
        writer_rng.gauss(0, 0.13) * key_width,
        writer_rng.gauss(0, 0.10) * key_height,
    )
    rotation = writer_rng.uniform(-0.07, 0.07)
    noise = writer_rng.uniform(0.012, 0.055) * key_width
    correlation = writer_rng.uniform(35.0, 95.0)
    curve = rng.uniform(0.07, 0.22)
    path = []
    time = 0.0
    repeat_modes = []

    def append(point, dt):
        nonlocal time
        time += dt
        path.append((time, point[0], point[1]))

    append(points[0], 0.0)
    for i, (a, d) in enumerate(zip(points, points[1:])):
        if visited[i] == visited[i + 1]:
            # Dwell or a small return loop signals an intentional repeated key;
            # labels retain both key IDs so a CTC blank can separate them.
            duration = rng.uniform(60.0, 155.0) * pace
            n = max(3, round(duration * rate / 1000))
            loop = rng.random() < 0.6
            repeat_modes.append("loop" if loop else "dwell")
            for j in range(1, n + 1):
                theta = 2 * math.pi * j / n
                radius = 0.13 * key_width * math.sin(math.pi * j / n) if loop else 0.0
                append(
                    (a[0] + radius * math.cos(theta), a[1] + radius * math.sin(theta)),
                    duration / n,
                )
            continue
        prev = points[max(0, i - 1)]
        after = points[min(len(points) - 1, i + 2)]
        b = (a[0] + curve * (d[0] - prev[0]), a[1] + curve * (d[1] - prev[1]))
        c = (d[0] - curve * (after[0] - a[0]), d[1] - curve * (after[1] - a[1]))
        duration = (
            (45.0 + 63.0 * math.log2(1.0 + distance(a, d) / max(key_width, 1.0)))
            * pace
            * rng.uniform(0.75, 1.3)
        )
        n = max(3, round(duration * rate / 1000.0))
        for j in range(1, n + 1):
            append(bezier(a, b, c, d, minimum_jerk(j / n)), duration / n)
        if rng.random() < 0.3:
            dwell = rng.uniform(5.0, 40.0) * pace
            for _ in range(max(1, round(dwell * rate / 1000.0))):
                append(d, dwell / max(1, round(dwell * rate / 1000.0)))
    overshoot = rng.random() < 0.3 and len(points) > 1
    if overshoot:
        a, d = points[-2:]
        length = max(distance(a, d), 1.0)
        amount = rng.uniform(0.05, 0.24) * key_width
        over = (
            d[0] + (d[0] - a[0]) / length * amount,
            d[1] + (d[1] - a[1]) / length * amount,
        )
        for target in [over, d]:
            start = path[-1][1:]
            duration = rng.uniform(20.0, 50.0) * pace
            n = max(2, round(duration * rate / 1000.0))
            for j in range(1, n + 1):
                u = minimum_jerk(j / n)
                append(
                    (
                        start[0] + (target[0] - start[0]) * u,
                        start[1] + (target[1] - start[1]) * u,
                    ),
                    duration / n,
                )
    # Rotation is a motor deviation around the first key; runtime layout remains
    # authoritative. Separate exported densities/forms provide physical variants.
    anchor = points[0]
    nx = ny = 0.0
    last_time = 0.0
    out = []
    for t, x, y in path:
        dt = max(t - last_time, 1.0)
        rho = math.exp(-dt / correlation)
        scale = noise * math.sqrt(1 - rho * rho)
        nx = rho * nx + rng.gauss(0, scale)
        ny = rho * ny + rng.gauss(0, scale)
        last_time = t
        dx = x - anchor[0]
        dy = y - anchor[1]
        x = (
            anchor[0]
            + dx * math.cos(rotation)
            - dy * math.sin(rotation)
            + thumb[0]
            + nx
        )
        y = (
            anchor[1]
            + dx * math.sin(rotation)
            + dy * math.cos(rotation)
            + thumb[1]
            + ny
        )
        timestamp = max(out[-1]["t"] + 1 if out else 0, round(t))
        out.append(
            {
                "t": timestamp,
                "x": x / layout["canvas_width"],
                "y": y / layout["canvas_height"],
            }
        )
    original_point_count = len(out)
    # Replay the native bounded collector, rather than training on trajectories
    # which cannot reach the deployed recognizer. Every generated sample enters
    # the collector; its endpoints and timing stay intact after compaction.
    bounded = []
    for point in out:
        if len(bounded) == 256:
            bounded = bounded[::2]
        bounded.append(point)
    out = bounded
    model_keys = sorted(physical_keys(layout), key=lambda key: key["key_id"])
    index = {key["key_id"]: i for i, key in enumerate(model_keys)}
    labels = [index[key["key_id"]] for key in selected]
    collapsed = [k for i, k in enumerate(labels) if i == 0 or labels[i - 1] != k]
    return {
        "schema": "fumo.synthetic-gesture.v1",
        "id": hashlib.sha256(
            f"{seed}:{fingerprint}:{entry['codes']}:{writer}".encode()
        ).hexdigest(),
        "synthetic": True,
        "split": split,
        "synthetic_writer": f"{split}:{writer % 32}",
        "locale": layout["locale"],
        "input_scheme": layout["input_scheme"],
        "layout_id": layout["layout_id"],
        "layout_sha256": fingerprint,
        "density": layout["density"],
        "form": layout["form"],
        "text": entry["text"],
        "reading": entry.get("reading", entry["codes"]),
        "word": "".join(visited),
        "session": f"synthetic:{split}:{writer % 32}",
        "input_codes": entry["codes"],
        "visited_codes": "".join(visited),
        "label_key_ids": labels,
        "collapsed_visit_key_ids": collapsed,
        "canvas_width": layout["canvas_width"],
        "canvas_height": layout["canvas_height"],
        "key_geometry": [
            {
                "key_id": key["key_id"],
                "letter": key["code"],
                "cx": center(key)[0] / layout["canvas_width"],
                "cy": center(key)[1] / layout["canvas_height"],
                "rx": (key["right"] - key["left"]) / (2 * layout["canvas_width"]),
                "ry": (key["bottom"] - key["top"]) / (2 * layout["canvas_height"]),
            }
            for key in model_keys
        ],
        "data": out,
        "original_point_count": original_point_count,
        "native_compacted": len(out) != original_point_count,
        "motion": {
            "minimum_jerk": True,
            "correlated_jitter": True,
            "thumb_bias_key_widths": [thumb[0] / key_width, thumb[1] / key_width],
            "hand_preference": hand,
            "rotation_radians": rotation,
            "sample_hz": rate,
            "pace": pace,
            "repeat_modes": repeat_modes,
            "overshoot": overshoot,
        },
    }


def corpus(path):
    for line in path.open():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("{"):
            row = json.loads(line)
            codes = row.get(
                "codes", row.get("input_codes", row.get("word", row.get("text", "")))
            )
            text = row.get("text", row.get("word", codes))
            yield {
                "codes": codes,
                "text": text,
                "reading": row.get("reading", codes),
                "frequency": max(1, int(row.get("frequency", 1))),
            }
        else:
            word, sep, frequency = line.rpartition("\t")
            if not sep:
                word, frequency = line, "1"
            yield {
                "codes": word,
                "text": word,
                "reading": word,
                "frequency": max(1, int(frequency)),
            }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--layouts", nargs="+", required=True, type=pathlib.Path)
    p.add_argument("--corpus", required=True, type=pathlib.Path)
    p.add_argument("--output", required=True, type=pathlib.Path)
    p.add_argument("--count", type=int, default=10000)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--source-license", required=True, choices=sorted(LICENSES))
    p.add_argument("--source-url", required=True)
    p.add_argument("--source-revision", required=True)
    p.add_argument("--notice", type=pathlib.Path)
    p.add_argument("--omit-apostrophe-rate", type=float, default=0.8)
    a = p.parse_args()
    assert a.count > 0 and 0 <= a.omit_apostrophe_rate <= 1
    layouts = [json.loads(path.read_text()) for path in a.layouts]
    for layout in layouts:
        layout["_fingerprint"] = hashlib.sha256(
            json.dumps(layout, sort_keys=True, separators=(",", ":")).encode()
        ).hexdigest()
    assert all(
        layout["schema"] == "fumo.native-gesture-layout.v1" for layout in layouts
    )
    entries = list(corpus(a.corpus))
    eligible = []
    excluded = collections.Counter()
    for layout in layouts:
        usable = []
        for row in entries:
            mapped = map_codes(row["codes"], layout)
            if mapped and 2 <= len(mapped) <= 30:
                usable.append(row)
            else:
                excluded[layout["layout_id"]] += 1
        if not usable:
            raise ValueError(
                f"no corpus codes represented by {layout['layout_id']}; provide language-specific key codes, not final CJK text"
            )
        cumulative = []
        total = 0.0
        for row in usable:
            total += math.sqrt(row["frequency"])
            cumulative.append(total)
        eligible.append((usable, cumulative))
    rng = random.Random(a.seed)
    a.output.parent.mkdir(parents=True, exist_ok=True)
    counts = collections.Counter()
    words = {k: set() for k in ["train", "validation", "test"]}
    # Gzip mtime is fixed for byte-for-byte reproducibility.
    raw = a.output.open("wb")
    stream = (
        gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0)
        if a.output.suffix == ".gz"
        else raw
    )
    import io

    with io.TextIOWrapper(stream, encoding="utf-8") as out:
        for i in range(a.count):
            li = i % len(layouts)
            pool, cumulative = eligible[li]
            row = pool[bisect.bisect_left(cumulative, rng.random() * cumulative[-1])]
            record = generate(layouts[li], row, a.seed, i, a.omit_apostrophe_rate)
            counts[record["split"]] += 1
            words[record["split"]].add(
                (
                    record["locale"],
                    record["input_scheme"],
                    lower_codes(
                        "".join(map_codes(row["codes"], layouts[li])), record["locale"]
                    ),
                )
            )
            out.write(
                json.dumps(record, separators=(",", ":"), ensure_ascii=False) + "\n"
            )
    raw.close()
    assert all(
        not (words[x] & words[y])
        for x, y in [("train", "validation"), ("train", "test"), ("validation", "test")]
    )
    manifest = {
        "schema": "fumo.synthetic-provenance.v1",
        "seed": a.seed,
        "rows": a.count,
        "splits": dict(counts),
        "word_groups": {k: len(v) for k, v in words.items()},
        "source": {
            "license": a.source_license,
            "url": a.source_url,
            "revision": a.source_revision,
            "sha256": hashlib.sha256(a.corpus.read_bytes()).hexdigest(),
            "notice": a.notice.read_text() if a.notice else None,
        },
        "layouts": [
            {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
            for path in a.layouts
        ],
        "excluded_unrepresentable_or_length": dict(excluded),
        "output_sha256": hashlib.sha256(a.output.read_bytes()).hexdigest(),
        "generator_sha256": hashlib.sha256(
            pathlib.Path(__file__).read_bytes()
        ).hexdigest(),
        "caveats": [
            "Synthetic data is augmentation, never evidence of human swipe accuracy.",
            "Word/code groups and synthetic writers are split; these are not real held-out participants.",
            "Language engine must convert keycodes to readings/characters; final CJK text is never assumed to be a Latin word.",
        ],
    }
    a.output.with_name(a.output.name + ".manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n"
    )
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
