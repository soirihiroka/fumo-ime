#!/usr/bin/env python3
"""Verify the native shader against the pinned, licensed AOSP source.

Only the optional Android child shader mask is replaced: the shared native UI
control supplies its actual shape and viewport clip chain on the Skia canvas.
"""

from pathlib import Path
import base64
import urllib.request
import hashlib
import json
import re

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "ime-engine/crates/ime-render/assets/aosp-ripple"


CACHE = ROOT / "ime-engine/target/aosp-ripple"


def upstream(source):
    """Only the reference audit needs AOSP Java. Verify downloaded and cached bytes."""
    url = source["url"]
    path = CACHE / url.rsplit("/", 1)[-1]
    if path.exists():
        raw = path.read_bytes()
    else:
        with urllib.request.urlopen(url + "?format=TEXT", timeout=60) as response:
            raw = base64.b64decode(response.read(), validate=True)
    if hashlib.sha256(raw).hexdigest() != source["sha256"]:
        raise ValueError(f"Unexpected AOSP source digest for {path.name}")
    if not path.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
    return path


def main():
    receipt = json.loads((ASSETS / "sources.json").read_text())
    references = [upstream(source) for source in receipt["sources"]]
    java = next(p for p in references if p.name == "RippleShader.java").read_text()
    parts = []
    for name in ("SHADER_UNIFORMS", "SHADER_LIB", "SHADER_MAIN"):
        section = java.split("private static final String " + name + " =", 1)[1].split(
            "private static final", 1
        )[0]
        parts.extend(
            json.loads(token) for token in re.findall(r'"(?:\\.|[^"\\])*"', section)
        )
    shader = "".join(parts)
    shader = shader.replace("uniform float in_hasMask;\n", "").replace(
        "uniform shader in_shader;\n", ""
    )
    shader = shader.replace(
        "    float mask = in_hasMask == 1. ? in_shader.eval(p).a > 0. ? 1. : 0. : 1.;\n",
        "",
    )
    shader = shader.replace(
        "return mix(waveColor, sparkleColor, sparkleAlpha) * mask;",
        "return mix(waveColor, sparkleColor, sparkleAlpha);",
    )
    actual = (ASSETS / "ripple.sksl").read_text()
    actual = actual[actual.index("uniform vec2 in_origin;") :].strip()
    assert actual == shader.strip(), (
        "Native ripple shader differs from the pinned AOSP equations"
    )
    print(
        f"PASS: {len(receipt['sources'])} pinned AOSP source hashes; native shader equations match upstream exactly (canvas mask adaptation only)."
    )


if __name__ == "__main__":
    main()
