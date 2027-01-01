#!/usr/bin/env python3
"""Create byte-preserving, deterministic gzip language assets for static Pages.

Only the small catalog is a build input. Compressed download objects and the
published catalog copy are written beneath ignored dist/language-data.
English and the three native-script packs are also shipped as verified runtime assets.
"""

from pathlib import Path
import argparse
import gzip
import hashlib
import json
import shutil

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "ime-engine/data"
CATALOG = DATA / "language-packs/catalog.json"
BUNDLED = {"en", "he", "ar", "hi"}
LATIN = "en de es fr it ru cs da el fi hr lt lv nb nl pl pt pt-PT ro sl sr sv tr he ar hi".split()


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def valid_gzip(path, expected, size):
    try:
        with gzip.open(path, "rb") as stream:
            digest = hashlib.sha256()
            total = 0
            while block := stream.read(1024 * 1024):
                total += len(block)
                digest.update(block)
        return total == size and digest.hexdigest() == expected
    except (OSError, EOFError):
        return False


def source_files():
    packs = {}
    for language in LATIN:
        key = {"pt": "pt-br", "pt-PT": "pt-pt"}.get(language, language)
        packs[language] = [
            f"latin-dictionaries/{language}.bin",
            f"latin-key-models/{key}.msgpack",
        ]
    packs["ja"] = [
        "japanese-lexicon/lexicon.bin",
        "japanese-lexicon/swipe.bin",
        "japanese-key-models/japanese.msgpack",
    ]
    packs["zh"] = sorted(
        str(path.relative_to(DATA))
        for directory, pattern in [
            ("chinese-packed", "*"),
            ("chinese-key-models", "*.msgpack"),
            ("pinyin-swipe", "*.bin"),
        ]
        for path in (DATA / directory).glob(pattern)
        if path.suffix in {".bin", ".index", ".msgpack"}
    )
    packs["ko"] = sorted(
        str(path.relative_to(DATA))
        for path in (DATA / "korean-lexicon").iterdir()
        if path.suffix in {".bin", ".fst"}
    )
    return packs


def build(output):
    objects = output / "v1"
    objects.mkdir(parents=True, exist_ok=True)
    packs = []
    for language, paths in source_files().items():
        files = []
        for relative in sorted(paths):
            source = DATA / relative
            digest = sha(source)
            target = objects / f"{digest}.gz"
            if not valid_gzip(target, digest, source.stat().st_size):
                temporary = target.with_suffix(".partial")
                with source.open("rb") as original, temporary.open("wb") as compressed:
                    with gzip.GzipFile(
                        filename="",
                        mode="wb",
                        fileobj=compressed,
                        compresslevel=9,
                        mtime=0,
                    ) as stream:
                        shutil.copyfileobj(original, stream, 1024 * 1024)
                temporary.replace(target)
            if not valid_gzip(target, digest, source.stat().st_size):
                raise ValueError(
                    f"Language gzip does not preserve original bytes: {relative}"
                )
            if target.stat().st_size > 25 * 1024 * 1024:
                raise ValueError(f"Pages asset exceeds 25 MiB: {relative}")
            files.append(
                {
                    "path": relative,
                    "sha256": digest,
                    "bytes": source.stat().st_size,
                    "gzip_sha256": sha(target),
                    "gzip_bytes": target.stat().st_size,
                    "url": f"language-data/v1/{digest}.gz",
                }
            )
        identity = [
            {key: file[key] for key in ("path", "sha256", "bytes")} for file in files
        ]
        revision = hashlib.sha256(
            json.dumps(identity, sort_keys=True, separators=(",", ":")).encode()
        ).hexdigest()
        if language in BUNDLED:
            for file in files:
                # aapt transparently inflates and strips .gz assets. Keep these
                # exact compressed bytes under an opaque .pack suffix instead.
                bundled = (
                    DATA
                    / "language-packs/bundled"
                    / (file["url"].removesuffix(".gz") + ".pack")
                )
                bundled.parent.mkdir(parents=True, exist_ok=True)
                compressed = objects / (file["sha256"] + ".gz")
                if not bundled.is_file() or sha(bundled) != file["gzip_sha256"]:
                    shutil.copyfile(compressed, bundled)
        packs.append(
            {
                "id": language,
                "revision": revision,
                "bytes": sum(file["bytes"] for file in files),
                "download_bytes": sum(file["gzip_bytes"] for file in files),
                "files": files,
            }
        )
    # This directory contains only generator-owned shipped pack objects.
    bundled_root = DATA / "language-packs/bundled"
    expected = {
        bundled_root / (file["url"].removesuffix(".gz") + ".pack")
        for pack in packs
        if pack["id"] in BUNDLED
        for file in pack["files"]
    }
    for obsolete in [*bundled_root.rglob("*.gz"), *bundled_root.rglob("*.pack")]:
        if obsolete not in expected:
            obsolete.unlink()
    catalog = {"schema_version": 1, "packs": packs}
    encoded = (json.dumps(catalog, ensure_ascii=False, indent=2) + "\n").encode()
    CATALOG.parent.mkdir(parents=True, exist_ok=True)
    if not CATALOG.is_file() or CATALOG.read_bytes() != encoded:
        CATALOG.write_bytes(encoded)
    (output / "catalog.json").write_bytes(encoded)
    print(
        json.dumps(
            {
                "packs": len(packs),
                "original_bytes": sum(p["bytes"] for p in packs),
                "download_bytes": sum(p["download_bytes"] for p in packs),
                "catalog_sha256": hashlib.sha256(encoded).hexdigest(),
            }
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "dist/language-data")
    args = parser.parse_args()
    build(args.output)
