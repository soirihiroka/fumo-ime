"""Shared, decoder-independent scoring contract for real gesture comparisons."""

import math
import unicodedata

BOUNDARY_PUNCTUATION = '.,!?:;()[]{}"“”'


def canonical(word):
    """Sentence punctuation is outside a letter gesture; apostrophes remain."""
    return unicodedata.normalize("NFC", word.lower()).strip(BOUNDARY_PUNCTUATION)


def invalid_reason(row):
    letters = "".join(c for c in row.get("word", "").lower() if "a" <= c <= "z")
    if row.get("distance", 0) > 1000:
        return "skip-sentinel"
    if not 2 <= len(letters) <= 30:
        return "non-glide-word-length"
    points = row.get("data") or []
    if len(points) < 4:
        return "insufficient-points"
    if any(not math.isfinite(p[k]) for p in points for k in ["t", "x", "y"]):
        return "nonfinite"
    if any(p[k] < -0.5 or p[k] > 1.5 for p in points for k in ["x", "y"]):
        return "out-of-bounds"
    times = [p["t"] for p in points]
    duration = max(times) - min(times)
    if not 0 < duration <= 20000:
        return "duration"
    return None


def metrics(rows):
    n = len(rows)
    return {
        "count": n,
        "top1": sum(
            bool(r["candidates"])
            and canonical(r["candidates"][0]) == canonical(r["target"])
            for r in rows
        )
        / max(n, 1),
        "top3": sum(
            canonical(r["target"]) in [canonical(w) for w in r["candidates"][:3]]
            for r in rows
        )
        / max(n, 1),
    }


def word_only_candidates(candidates, vocabulary):
    """Supplemental recognizer view; preserve displayed candidates separately."""
    seen = set()
    result = []
    for candidate in candidates:
        word = canonical(candidate)
        if word in vocabulary and word not in seen:
            seen.add(word)
            result.append(word)
    return result
