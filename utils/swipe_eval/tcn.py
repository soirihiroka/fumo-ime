#!/usr/bin/env python3
"""Evaluate the pinned MIT Compose Keyboard TCN on genuine held-out traces.

External source: xxparthparekhxx/keyboard 01cc732a04bf2c9c5aba45b12bf40d5efd25adbf
Copyright (c) 2026 Parth Parekh, MIT. Uses that source's model and CTC beam; optional Unicode key mapping is explicit.
Model weights are flat float32 data, never a pickle/checkpoint executable.
"""

import argparse
import hashlib
import json
import math
import multiprocessing
import pathlib
import struct
import sys
import time
import unicodedata
import numpy as np
import torch


def canonical(word):
    return unicodedata.normalize("NFC", word.lower()).strip('.,!?:;()[]{}"“”')


def tensors(path):
    data = pathlib.Path(path).read_bytes()
    at = 0

    def integer():
        nonlocal at
        n = struct.unpack_from("<i", data, at)[0]
        at += 4
        return n

    assert data[:4] == b"SWEN"
    at = 4
    assert integer() == 1
    count = integer()
    result = {}
    for _ in range(count):
        n = integer()
        name = data[at : at + n].decode()
        at += n
        dims = tuple(integer() for _ in range(integer()))
        n = math.prod(dims)
        result[name] = torch.from_numpy(
            np.frombuffer(data, dtype="<f4", count=n, offset=at).reshape(dims).copy()
        )
        at += n * 4
    assert at == len(data)
    return result


def load_model(source, weights):
    sys.path.insert(0, str(pathlib.Path(source) / "ml"))
    from swipe.model import SwipeEncoder

    m = SwipeEncoder().eval()
    t = tensors(weights)

    def copy(parameter, name):
        with torch.no_grad():
            parameter.copy_(t[name].reshape(parameter.shape))

    copy(m.features.kern, "savgol")
    copy(m.stem.weight, "stem.w")
    copy(m.stem.bias, "stem.b")
    for i, b in enumerate(m.blocks):
        # Released tensors already fold BN into the depthwise convolution.
        b.bn = torch.nn.Identity()
        for name, p in [
            ("dw.w", b.dw.weight),
            ("dw.b", b.dw.bias),
            ("pw1.w", b.pw1.weight),
            ("pw1.b", b.pw1.bias),
            ("grn.g", b.grn.gamma),
            ("grn.b", b.grn.beta),
            ("pw2.w", b.pw2.weight),
            ("pw2.b", b.pw2.bias),
            ("se1.w", b.se.fc1.weight),
            ("se1.b", b.se.fc1.bias),
            ("se2.w", b.se.fc2.weight),
            ("se2.b", b.se.fc2.bias),
        ]:
            copy(p, f"b{i}.{name}")
    m.adapter_bn = torch.nn.Identity()
    for name, p in [
        ("adapter.w", m.adapter.weight),
        ("adapter.b", m.adapter.bias),
        ("coeff.w", m.coeff.weight),
        ("coeff.b", m.coeff.bias),
        ("gate.w", m.gate.weight),
        ("gate.b", m.gate.bias),
    ]:
        copy(p, name)
    return m


def parity(m, path):
    data = pathlib.Path(path).read_bytes()
    assert data[:4] == b"SWRF"
    assert struct.unpack_from("<i", data, 4)[0] == 1
    at = 8
    arrays = []
    for _ in range(5):
        n = struct.unpack_from("<i", data, at)[0]
        at += 4
        arrays.append(np.frombuffer(data, dtype="<f4", count=n, offset=at).copy())
        at += 4 * n
    xy = torch.from_numpy(arrays[0].reshape(1, 2, 64))
    keys = torch.from_numpy(arrays[1].reshape(1, 26, 2))
    with torch.no_grad():
        features = m.features(xy)
        lp, gate = m(xy, keys)
    errors = {
        k: float(np.max(np.abs(a.detach().numpy().ravel() - b)))
        for k, a, b in [
            ("features", features, arrays[2]),
            ("log_probs", lp, arrays[3]),
            ("gate", gate, arrays[4]),
        ]
    }
    assert max(errors.values()) < 0.0005, errors
    return errors


def preprocess(row, dynamic=False):
    word = row.get("word", "")
    letters = (
        "".join(c for c in word.lower() if c.isalpha())
        if dynamic
        else "".join(c for c in word.lower() if "a" <= c <= "z")
    )
    if row.get("distance", 0) > 1000:
        return None, "skip-sentinel"
    if not 2 <= len(letters) <= 30:
        return None, "non-glide-word-length"
    points = row.get("data") or []
    if len(points) < 4:
        return None, "insufficient-points"
    a = np.array([[p["t"], p["x"], p["y"]] for p in points], dtype=np.float64)
    if not np.isfinite(a).all():
        return None, "nonfinite"
    if a[:, 1:].min() < -0.5 or a[:, 1:].max() > 1.5:
        return None, "out-of-bounds"
    a = a[np.argsort(a[:, 0], kind="stable")]
    ts = a[:, 0] - a[0, 0]
    duration = ts[-1]
    if duration <= 0 or duration > 20000:
        return None, "duration"
    # Preserve the publisher's two-stage60Hz then64-time-point resampling.
    t60 = np.linspace(0, duration, max(int(duration / 1000 * 60) + 1, 2))
    target = np.linspace(0, duration, 64)
    xy = np.array(
        [np.interp(target, t60, np.interp(t60, ts, a[:, i])) for i in [1, 2]],
        np.float32,
    )
    return xy, None


TRIE = None
LOGPS = None
BEAM = 100


def decode(index):
    from swipe.beam import beam_search

    began = time.perf_counter()
    r = beam_search(LOGPS[index], TRIE, beam_width=BEAM, max_results=10)
    return [w for w, _ in r], (time.perf_counter() - began) * 1000


def main():
    global TRIE, LOGPS, BEAM
    p = argparse.ArgumentParser()
    p.add_argument("--source", required=True)
    p.add_argument("--weights", required=True)
    p.add_argument("--parity", required=True)
    p.add_argument("--dataset", required=True)
    p.add_argument("--layout", required=True)
    p.add_argument("--lexicon", required=True)
    p.add_argument("--output", required=True)
    p.add_argument("--processes", type=int, default=8)
    p.add_argument("--beam", type=int, default=100)
    p.add_argument("--dynamic-alphabet", action="store_true")
    a = p.parse_args()
    torch.set_num_threads(1)
    m = load_model(a.source, a.weights)
    proof = parity(m, a.parity)
    print("parity", proof, flush=True)
    from swipe.beam import build_trie

    spec = json.loads(pathlib.Path(a.layout).read_text())
    labels = (
        [k["letter"] for k in spec["keys"] if len(k["letter"]) == 1]
        if a.dynamic_alphabet
        else list("abcdefghijklmnopqrstuvwxyz")
    )
    key_index = {c: i for i, c in enumerate(labels)}

    def tokens(word):
        result = []
        for c in word.lower():
            if c in key_index:
                result.append(key_index[c])
                continue
            if a.dynamic_alphabet:
                folded = unicodedata.normalize(
                    "NFD", {"ß": "ss", "œ": "oe", "æ": "ae"}.get(c, c)
                )
                for part in folded:
                    if unicodedata.combining(part):
                        continue
                    if part in key_index:
                        result.append(key_index[part])
                    elif part.isalpha():
                        return []
            elif "a" <= c <= "z":
                result.append(ord(c) - 97)
        return result

    lx = []
    freq = []
    for line in pathlib.Path(a.lexicon).read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        word, score = line.rsplit("\t", 1)
        letters = tokens(word)
        if not 1 <= len(letters) <= 22:
            continue
        lx.append(canonical(word))
        freq.append(int(score))
    # Highest frequency spelling wins aliases, exactly as the publisher's trie.
    if a.dynamic_alphabet:
        from swipe import beam as beam_module

        beam_module.BLANK = len(labels)
        TRIE = beam_module.TrieNode()
        for word, score in zip(lx, freq):
            node = TRIE
            for token in tokens(word):
                node = node.children.setdefault(token, beam_module.TrieNode())
            if node.word is None or score > node.score:
                node.word = word
                node.score = score
    else:
        TRIE = build_trie(lx, freq)
    effective = set()
    stack = [TRIE]
    while stack:
        node = stack.pop()
        stack.extend(node.children.values())
        if node.word is not None:
            effective.add(canonical(node.word))
    rows = [
        json.loads(line) for line in pathlib.Path(a.dataset).read_text().splitlines()
    ]
    valid = []
    indices = []
    reasons = {}
    results = []
    for i, row in enumerate(rows):
        xy, reason = preprocess(row, a.dynamic_alphabet)
        results.append(
            {
                "index": i,
                "id": row.get("id"),
                "session": row.get("session"),
                "target": canonical(row["word"]),
                "valid": reason is None,
                "invalid_reason": reason,
                "in_effective_lexicon": canonical(row["word"]) in effective,
                "candidates": [],
            }
        )
        if reason:
            reasons[reason] = reasons.get(reason, 0) + 1
        else:
            indices.append(i)
            valid.append(xy)
    centers = {k["letter"]: [k["cx"], k["cy"]] for k in spec["keys"]}
    keys = torch.tensor([centers[c] for c in labels], dtype=torch.float32)

    def row_keys(row):
        if not row.get("key_geometry"):
            return keys
        current = {k["letter"]: [k["cx"], k["cy"]] for k in row["key_geometry"]}
        return torch.tensor([current[c] for c in labels], dtype=torch.float32)

    LOGPS = np.empty((len(valid), 32, len(labels) + 1), np.float32)
    forward = []
    with torch.no_grad():
        # Single-case latency is measured independently of throughput batching.
        for xy in valid[:10]:
            m(torch.from_numpy(xy[None]), keys[None])
        for j, xy in enumerate(valid):
            current_keys = row_keys(rows[indices[j]])
            began = time.perf_counter()
            lp, _ = m(torch.from_numpy(xy[None]), current_keys[None])
            forward.append((time.perf_counter() - began) * 1000)
            LOGPS[j] = lp.numpy()[0]
    BEAM = a.beam
    began = time.perf_counter()
    with multiprocessing.get_context("fork").Pool(a.processes) as pool:
        decoded = pool.map(decode, range(len(valid)), chunksize=16)
    for j, (candidates, ms) in enumerate(decoded):
        results[indices[j]].update(
            candidates=candidates, forward_ms=forward[j], beam_ms=ms
        )

    def metrics(records):
        n = len(records)
        return {
            "count": n,
            "top1": sum(
                bool(r["candidates"]) and r["candidates"][0] == r["target"]
                for r in records
            )
            / max(n, 1),
            "top3": sum(r["target"] in r["candidates"][:3] for r in records)
            / max(n, 1),
        }

    good = [r for r in results if r["valid"]]
    inside = [r for r in good if r["in_effective_lexicon"]]
    summary = {
        "engine": "MIT Compose Keyboard TCN",
        "source_revision": "01cc732a04bf2c9c5aba45b12bf40d5efd25adbf",
        "model_revision": "409f7ae27dc8de8af4ecc8ba9fb12a770b5b1ed6",
        "model_sha256": hashlib.sha256(
            pathlib.Path(a.weights).read_bytes()
        ).hexdigest(),
        "dataset_sha256": hashlib.sha256(
            pathlib.Path(a.dataset).read_bytes()
        ).hexdigest(),
        "lexicon_sha256": hashlib.sha256(
            pathlib.Path(a.lexicon).read_bytes()
        ).hexdigest(),
        "parity_max_abs_errors": proof,
        "beam": a.beam,
        "alphabet": labels,
        "dynamic_alphabet": a.dynamic_alphabet,
        "processes": a.processes,
        "raw": metrics(results),
        "valid": metrics(good),
        "valid_in_effective_lexicon": metrics(inside),
        "valid_oov": len(good) - len(inside),
        "invalid_reasons": reasons,
        "sessions": len({r["session"] for r in good}),
        "forward_single_thread_ms": {
            "p50": float(np.percentile(forward, 50)),
            "p95": float(np.percentile(forward, 95)),
        },
        "python_beam_parallel_wall_seconds": time.perf_counter() - began,
        "latency_note": "x86 CPU Torch forward, Python beam; not Android latency",
    }
    output = pathlib.Path(a.output)
    output.write_text(json.dumps({"summary": summary, "cases": results}, indent=2))
    np.save(output.with_suffix(".emissions.npy"), LOGPS)
    print(json.dumps(summary, indent=2), flush=True)


if __name__ == "__main__":
    main()
