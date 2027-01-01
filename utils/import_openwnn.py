"""Export pinned OpenWnn lexicon/POS data for the portable Rust engine."""

from __future__ import annotations

import argparse
import os
import re
import subprocess
from pathlib import Path

from aosp_sources import download


def export(repository: Path, *, check: bool = False) -> None:
    work = repository / "ime-engine/target/dictionary-export"
    work.mkdir(parents=True, exist_ok=True)
    copied = work / "upstream"
    # Only the host reader, its headers, and Japanese dictionary are required.
    files = ["libwnnJpnDic/WnnJpnDic.c"]
    files += [
        f"libwnnDictionary/engine/{name}.c"
        for name in (
            "ndcommon",
            "ndfdic",
            "ndbdic",
            "nj_str",
            "ndrdic",
            "neapi",
            "ndldic",
            "necode",
            "ndapi",
        )
    ]
    files += [
        f"libwnnDictionary/include/{name}.h"
        for name in (
            "nj_err",
            "nj_dic",
            "nj_lib",
            "nj_ext",
            "njx_lib",
            "njd",
        )
    ]
    for name in files:
        download("OpenWnn", f"libs/{name}", copied / name)
    dictionary = copied / "libwnnDictionary"
    header = dictionary / "include/nj_lib.h"
    text = header.read_text().replace(
        "typedef signed long    NJ_INT32;", "typedef int32_t NJ_INT32;"
    )
    text = text.replace(
        "typedef unsigned long  NJ_UINT32;", "typedef uint32_t NJ_UINT32;"
    )
    header.write_text("#include <stdint.h>\n" + text)
    reader = dictionary / "engine/ndbdic.c"
    # Expose the original prefix lookup to the Rust exporter. Its layout
    # and behavior stay in the pinned reader.
    reader.write_text(
        reader.read_text().replace(
            "static NJ_INT16 search_node(", "NJ_INT16 search_node("
        )
    )
    linked = dictionary / "engine/ndfdic.c"
    linked_text = linked.read_text().replace(
        "if (njd_connect_test(condition, DATA_FHINSI(data), DATA_BHINSI(data)))",
        "if (1) /* Export all records; Rust applies the exported POS matrix. */",
    )
    linked_text = re.sub(
        r"if \(\(con->hinsi.yominasi_fore == NULL\) \|\|\s*\(con->hinsi.foreSize == 0\)\) \{.*?return 0;\s*\}",
        "",
        linked_text,
        flags=re.DOTALL,
    )
    linked.write_text(linked_text)
    output = work / "output"
    output.mkdir(exist_ok=True)
    manifest = repository / "utils/openwnn-export/Cargo.toml"
    env = {
        **os.environ,
        "OPENWNN_SOURCE": str(copied),
        "CARGO_TARGET_DIR": str(work / "cargo"),
    }
    cargo = ["--locked", "--release", "--manifest-path", str(manifest)]
    if check:
        subprocess.run(["cargo", "test", *cargo], check=True, env=env)
    subprocess.run(["cargo", "run", *cargo, "--", str(output)], check=True, env=env)
    for name in ("japanese.msgpack", "japanese-connections.msgpack"):
        data = (output / name).read_bytes()
        target = repository / "ime-engine/data" / name
        if check:
            if target.read_bytes() != data:
                raise ValueError(f"OpenWnn export differs from {name}")
            print(f"Verified {name} ({len(data)} bytes)")
        else:
            target.write_bytes(data)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repository", type=Path, default=Path(__file__).resolve().parent.parent
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Run exporter tests and compare both outputs without rewriting shipped data",
    )
    args = parser.parse_args()
    export(args.repository.resolve(), check=args.check)


if __name__ == "__main__":
    main()
