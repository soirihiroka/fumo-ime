"""Export pinned OpenWnn lexicon/POS data for the portable Rust engine."""

from __future__ import annotations

import argparse
import re
import subprocess
from pathlib import Path

import msgpack
from aosp_sources import download


def export(repository: Path) -> None:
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
    reader.write_text(
        reader.read_text()
        + r"""
/* Export-only access to compressed reading trie; never part of the runtime. */
int export_has_prefix(NJ_DIC_HANDLE handle, NJ_CHAR *key, int length) {
    NJ_SEARCH_CONDITION condition = {0};
    NJ_SEARCH_LOCATION_SET location = {0};
    condition.operation = NJ_CUR_OP_FORE;
    condition.yomi = key;
    condition.ylen = length;
    location.loct.handle = handle;
    return search_node(&condition, &location) > 0;
}
int export_alphabet(NJ_DIC_HANDLE handle, NJ_CHAR *output) {
    int count = YOMI_INDX_CNT(handle) + 1;
    int size = YOMI_INDX_SIZE(handle);
    NJ_UINT8 *table = YOMI_INDX_TOP_ADDR(handle);
    for (int i = 0; i < count; ++i) {
        NJ_UINT8 *bytes = (NJ_UINT8 *)&output[i];
        bytes[0] = size == 2 ? table[i * size] : 0;
        bytes[1] = table[i * size + size - 1];
    }
    return count;
}
"""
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
    sources = [str(path) for path in sorted((dictionary / "engine").glob("*.c"))]
    executable = work / "export"
    subprocess.run(
        [
            "cc",
            "-O2",
            f"-I{dictionary / 'include'}",
            f"-I{dictionary}",
            str(repository / "utils/openwnn_export.c"),
            str(copied / "libwnnJpnDic/WnnJpnDic.c"),
            *sources,
            "-o",
            str(executable),
        ],
        check=True,
    )
    result = subprocess.run(
        [str(executable)], check=True, capture_output=True, text=True
    )
    words: set[tuple[str, str, int, int, int, int]] = set()
    connections: list[tuple[int, int]] = []
    for line in result.stdout.splitlines():
        fields = line.split("\t")
        if fields[0] == "C":
            connections.append((int(fields[1]), int(fields[2])))
        else:
            reading = bytes.fromhex(fields[2]).decode("utf-16-be")
            word = bytes.fromhex(fields[3]).decode("utf-16-be")
            words.add(
                (
                    reading,
                    word,
                    int(fields[1]),
                    int(fields[4]),
                    int(fields[5]),
                    int(fields[6]),
                )
            )
    data = repository / "ime-engine/data"
    with (data / "japanese.msgpack").open("wb") as output:
        msgpack.pack(sorted(words), output, use_bin_type=True)
    with (data / "japanese-connections.msgpack").open("wb") as output:
        msgpack.pack(connections, output, use_bin_type=True)
    print(
        f"Exported {len(words)} dictionary records and {len(connections)} POS connections"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repository", type=Path, default=Path(__file__).resolve().parent.parent
    )
    export(parser.parse_args().repository)


if __name__ == "__main__":
    main()
