#!/usr/bin/env python3
"""Regenerate shipped Korean tables from pinned Apache-2.0 source data.

The original compressed frequency source is retained; temporary decompression is
outside the repository. No model/data download or phone-side generation occurs.
"""

import argparse
import gzip
import hashlib
import json
import pathlib
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
DATA = ROOT / "ime-engine/data/korean-lexicon"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--check", action="store_true")
    a = p.parse_args()
    receipt = json.loads((DATA / "sources.json").read_text())
    for record in receipt["inputs"]:
        data = (DATA / record["file"]).read_bytes()
        assert len(data) == record["size"]
        assert hashlib.sha256(data).hexdigest() == record["sha256"], record["file"]
    with tempfile.TemporaryDirectory(prefix="fumo-korean-") as tmp:
        tmp = pathlib.Path(tmp)
        frequency = tmp / "frequency.tsv"
        frequency.write_bytes(
            gzip.decompress((DATA / "source/entity-freq.txt.gz").read_bytes())
        )
        destination = tmp / "compiled" if a.check else DATA
        subprocess.run(
            [
                "cargo",
                "run",
                "--manifest-path",
                str(ROOT / "ime-engine/Cargo.toml"),
                "--release",
                "-p",
                "ime-korean",
                "--example",
                "compile_korean_data",
                "--",
                str(frequency),
                str(destination),
                str(DATA / "source/profane.txt"),
            ],
            cwd=ROOT,
            check=True,
        )
        for record in receipt["outputs"]:
            data = (destination / record["file"]).read_bytes()
            assert len(data) == record["size"]
            assert hashlib.sha256(data).hexdigest() == record["sha256"], record["file"]
    print("Verified pinned Korean source and all compiled tables")


if __name__ == "__main__":
    main()
