"""Regenerate FUMO's original, short PCM key sounds (no external dependencies)."""

import math
import random
import struct
import wave
from pathlib import Path

RATE = 44100
OUTPUT = Path(__file__).resolve().parents[1] / "android/app/src/main/res/raw"


def generate(name, duration, sample):
    rng = random.Random(69)
    values = [sample(i / RATE, rng) for i in range(round(duration * RATE))]
    peak = max(abs(value) for value in values) or 1
    # Gentle headroom and edge fades keep samples quiet and avoid discontinuities.
    pcm = bytearray()
    for i, value in enumerate(values):
        edge = min(1, i / (RATE * 0.001), (len(values) - 1 - i) / (RATE * 0.006))
        pcm.extend(struct.pack("<h", round(value / peak * 0.65 * edge * 32767)))
    OUTPUT.mkdir(parents=True, exist_ok=True)
    with wave.open(str(OUTPUT / f"key_{name}.wav"), "wb") as out:
        out.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        out.writeframes(pcm)


def tone(hz, t):
    return math.sin(2 * math.pi * hz * t)


if __name__ == "__main__":
    generate(
        "mechanical",
        0.10,
        lambda t, r: (
            r.uniform(-1, 1) * math.exp(-t * 180)
            + 0.5 * tone(950, t) * math.exp(-t * 85)
            + (r.uniform(-0.5, 0.5) * math.exp(-(t - 0.025) * 220) if t >= 0.025 else 0)
        ),
    )
    generate(
        "soft",
        0.09,
        lambda t, r: (
            tone(260, t) * math.exp(-t * 75)
            + r.uniform(-0.12, 0.12) * math.exp(-t * 180)
        ),
    )
    generate(
        "typewriter",
        0.14,
        lambda t, r: (
            r.uniform(-1, 1) * math.exp(-t * 140)
            + 0.35 * tone(1700, t) * math.exp(-t * 55)
            + (r.uniform(-0.4, 0.4) * math.exp(-(t - 0.042) * 160) if t >= 0.042 else 0)
        ),
    )
    generate(
        "bubble",
        0.14,
        lambda t, r: (
            math.sin(2 * math.pi * (950 * t - 2400 * t * t)) * math.exp(-t * 32)
        ),
    )
    generate(
        "chime",
        0.28,
        lambda t, r: (tone(1320, t) + 0.4 * tone(1980, t)) * math.exp(-t * 22),
    )
    generate(
        "arcade",
        0.12,
        lambda t, r: (
            (1 if tone(880 if t < 0.045 else 1320, t) >= 0 else -1) * math.exp(-t * 30)
        ),
    )
