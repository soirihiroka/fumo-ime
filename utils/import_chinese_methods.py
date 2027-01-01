"""Regenerate offline Chinese method tables from pinned MIT/Apache upstreams.

No upstream engine code is linked; the positional MessagePack arrays are read by
Fumo's native decoder. Source hashes and full notices ship beside the tables.
"""

from __future__ import annotations
import argparse
import hashlib
import json
import struct
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCES = {
    "bopomofo": (
        "openvanilla/McBopomofo",
        "1cb01763f09dd72290021b7d880e668c59d02f82",
        [
            "Source/Data/BPMFBase.txt",
            "Source/Data/BPMFMappings.txt",
            "Source/Data/phrase.occ",
            "LICENSE.txt",
        ],
        "MIT",
    ),
    "cangjie": (
        "Jackchows/Cangjie5",
        "c9b64e77951cba48bdfa5de8eaedd1a908666b9b",
        ["Cangjie5.txt", "LICENSE"],
        "MIT",
    ),
    "wubi": (
        "kingzcheung/rime-wubi",
        "ee57fa7832ee1f3459eca8bc17d36aa246e16340",
        ["wubi86.dict.yaml", "LICENSE"],
        "Apache-2.0",
    ),
    "stroke": (
        "theajack/cnchar",
        "b8397db3e08e88ebbf8acf92b5cbab1a7e4c1550",
        [
            "src/cnchar/plugin/order/dict/stroke-table.json",
            "src/cnchar/plugin/order/dict/stroke-order-jian.json",
            "src/cnchar/plugin/trad/dict/stroke-order-trad.json",
            "LICENSE",
        ],
        "MIT",
    ),
}


def pack(value):
    if isinstance(value, str):
        b = value.encode()
        n = len(b)
        return (
            bytes([0xA0 + n])
            if n < 32
            else b"\xda" + struct.pack(">H", n)
            if n < 65536
            else b"\xdb" + struct.pack(">I", n)
        ) + b
    if isinstance(value, (list, tuple)):
        n = len(value)
        return (
            bytes([0x90 + n])
            if n < 16
            else b"\xdc" + struct.pack(">H", n)
            if n < 65536
            else b"\xdd" + struct.pack(">I", n)
        ) + b"".join(map(pack, value))
    if isinstance(value, (int, float)):
        return b"\xcb" + struct.pack(">d", float(value))
    raise TypeError(type(value))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--cache", type=Path, default=ROOT / "ime-engine/target/chinese-source"
    )
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)
    data = {}
    receipt = {}
    licenses = ROOT / "ime-engine/licenses"
    licenses.mkdir(exist_ok=True)
    for name, (repo, commit, files, license_id) in SOURCES.items():
        data[name] = {}
        receipt[name] = {
            "repository": repo,
            "commit": commit,
            "license": license_id,
            "files": [],
        }
        for file in files:
            url = f"https://raw.githubusercontent.com/{repo}/{commit}/{file}"
            cache = args.cache / (name + "-" + Path(file).name)
            if not cache.exists():
                cache.write_bytes(urllib.request.urlopen(url).read())
            b = cache.read_bytes()
            data[name][Path(file).name] = b.decode("utf8")
            receipt[name]["files"].append(
                {"url": url, "sha256": hashlib.sha256(b).hexdigest(), "bytes": len(b)}
            )
            if file.startswith("LICENSE"):
                (licenses / ("Chinese-" + name + "-LICENSE")).write_bytes(b)
    counts = {}
    for line in data["bopomofo"]["phrase.occ"].splitlines():
        s = line.split()
        if len(s) == 2:
            try:
                counts[s[0]] = float(s[1])
            except ValueError:
                pass
    records = {}
    syllables = {}
    for line in data["bopomofo"]["BPMFBase.txt"].splitlines():
        s = line.split()
        if len(s) >= 3:
            text, reading, pinyin = s[:3]
            syllables.setdefault(
                reading, pinyin.rstrip("12345").replace("u:", "v").replace("ü", "v")
            )
            records[(reading, text)] = max(
                counts.get(text, 1), records.get((reading, text), 0)
            )
    for line in data["bopomofo"]["BPMFMappings.txt"].splitlines():
        s = line.split()
        if len(s) >= 2:
            records[(" ".join(s[1:]), s[0])] = max(1, counts.get(s[0], 1))
    output = ROOT / "ime-engine/data"

    def save(name, rows):
        path = output / name
        path.write_bytes(pack(rows))
        receipt[name] = {
            "records": len(rows),
            "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        }
        print(name, len(rows), path.stat().st_size)

    save(
        "bopomofo.msgpack",
        [(reading, text, freq) for (reading, text), freq in sorted(records.items())],
    )
    save("bopomofo-pinyin.msgpack", sorted(syllables.items()))
    shapes = []
    for line in data["cangjie"]["Cangjie5.txt"].splitlines():
        s = line.split("\t")
        if len(s) >= 2 and s[1].isascii() and s[1].isalpha():
            shapes.append((s[1].lower(), s[0], max(1, counts.get(s[0], 1))))
    save("cangjie5.msgpack", shapes)
    rows = []
    active = False
    for line in data["wubi"]["wubi86.dict.yaml"].splitlines():
        if line.strip() == "...":
            active = True
            continue
        if not active:
            continue
        s = line.split("\t")
        if len(s) >= 2 and s[1].isascii() and s[1].isalpha():
            rows.append(
                (
                    s[1].lower(),
                    s[0],
                    max(
                        1,
                        counts.get(s[0], 0),
                        float(s[2]) if len(s) > 2 and s[2].isdigit() else 1,
                    ),
                )
            )
    save("wubi86.msgpack", rows)
    table = json.loads(data["stroke"]["stroke-table.json"])
    mapping = {}
    for key, description in table.items():
        name = description["name"]
        category = (
            "1"
            if name in ("横", "提")
            else "2"
            if name in ("竖", "竖钩")
            else "3"
            if name == "撇"
            else "4"
            if description["type"] == "平笔"
            else "5"
        )
        mapping[key] = category
    strokes = {}
    for file in ["stroke-order-jian.json", "stroke-order-trad.json"]:
        for character, letters in json.loads(data["stroke"][file]).items():
            if all(c in mapping for c in letters):
                strokes[character] = "".join(mapping[c] for c in letters)
    save(
        "stroke5.msgpack",
        [
            (code, text, max(1, counts.get(text, 1)))
            for text, code in sorted(strokes.items())
        ],
    )
    (output / "chinese-methods-sources.json").write_text(
        json.dumps(receipt, indent=2, ensure_ascii=False) + "\n"
    )


if __name__ == "__main__":
    main()
