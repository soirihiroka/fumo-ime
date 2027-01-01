"""Refresh the English supplemental lexicon from pinned permissive sources."""

from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import tarfile
import tomllib
import urllib.request
import zipfile

import import_english_context as context

ENGINE = Path(__file__).resolve().parents[1] / "ime-engine"
CACHE = ENGINE / "target/vocab"
DATA = ENGINE / "data/latin"
SCOWL = "https://github.com/en-wl/wordlist/releases/download/rel-2026.02.25"
REGIONS = {
    "US": "ac8e73310e951d88c52c2cf2ba54ceaca34f8486a81630ac8a75dc5f931179f9",
    "GB-ise": "d6fbb91ae7824c52fb02f74d7bc2cd9092f130faec60f42326a59437fa7247a3",
    "CA": "29fe0050408c35614f22bea84338b4256962c89f5ef25dac5038325bcb86f424",
    "AU": "f85471593b9744f64298c02d07fb62d58926bf81fb5e4552e2bac645bfa401e0",
    "US-large": "06ab5a2a12c29033f100988d3b0a5e53dcad40bf2473ccb78270619d1da99321",
}
CSPELL = "https://codeload.github.com/streetsidesoftware/cspell-dicts/tar.gz/04b42068da706e029e7bb20539ccceace7d5216a"
MODELS = "https://codeload.github.com/anomalyco/models.dev/tar.gz/2f8b673abe9fdae95f2afdc1cf2fc3913b157111"
SOURCES = {
    context.URL.rsplit("/", 1)[1]: (context.URL, context.DIGEST),
    **{
        region + ".zip": (f"{SCOWL}/hunspell-en_{region}-2026.02.25.zip", digest)
        for region, digest in REGIONS.items()
    },
    "dicts.tar.gz": (
        CSPELL,
        "62180a4b47851be5d6163b12ed13d0a9009742db2091351825b1f03c5793d6df",
    ),
    "models.tar.gz": (
        MODELS,
        "0f9850f7418d43628883a7db5ffdd1e8e06b3fa07879c488b74e31903ab0a5d3",
    ),
}
PACKAGES = {
    "en_shared",
    "companies",
    "en-slang",
    "data-science",
    "gaming-terms",
    "software-terms",
}


def sha(path: Path) -> str:
    with path.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()


def source(name: str) -> Path:
    url, expected = SOURCES[name]
    path = CACHE / name
    if not path.exists():
        tmp = path.with_suffix(".partial")
        with (
            urllib.request.urlopen(url, timeout=120) as response,
            tmp.open("wb") as out,
        ):
            shutil.copyfileobj(response, out)
        tmp.replace(path)
    if sha(path) != expected:
        raise ValueError(f"Unexpected checksum for {name}")
    return path


def forms(archive: zipfile.ZipFile):
    """Expand the pinned affix tables, including permitted prefix/suffix pairs."""

    def lines(ext: str):
        (name,) = (n for n in archive.namelist() if n.endswith(ext))
        return archive.read(name).decode().splitlines()

    rules = defaultdict(list)
    combine = set()
    for line in lines(".aff"):
        if not line.startswith(("PFX ", "SFX ")):
            continue
        kind, flag, *parts = line.split()
        if len(parts) == 2:
            if parts[0] == "Y":
                combine.add(flag)
            continue
        strip, add, pattern = parts
        rules[flag].append(
            (kind, "" if strip == "0" else strip, add, re.compile(pattern + "$"))
        )
    for line in lines(".dic")[1:]:
        root, _, flags = line.partition("/")
        if "c" in flags:
            continue
        blocked = "!" in flags
        yield root, blocked
        prefixes, suffixes = [], []
        for flag in flags:
            # Productive possessives are not independent lexical items.
            if flag == "M":
                continue
            for kind, strip, add, condition in rules[flag]:
                if kind == "PFX":
                    if strip or condition.pattern != ".$":
                        raise ValueError(f"Unsupported prefix rule for {flag}")
                    yield add + root, blocked
                    if flag in combine:
                        prefixes.append(add)
                elif condition.search(root):
                    word = root.removesuffix(strip) + add
                    yield word, blocked
                    if flag in combine:
                        suffixes.append(word)
        for prefix in prefixes:
            for word in suffixes:
                yield prefix + word, blocked


def read_text(tar: tarfile.TarFile, entry: tarfile.TarInfo) -> str:
    stream = tar.extractfile(entry)
    if stream is None:
        raise ValueError(entry.name)
    return stream.read().decode()


def main() -> None:
    CACHE.mkdir(parents=True, exist_ok=True)
    words: dict[str, tuple[str, int, bool]] = {}
    notices = {}
    counts = {}

    def add(word: str, weight: int, blocked: bool = False):
        if not 2 <= len(word) <= 48 or not all(c.isalpha() or c in "'-" for c in word):
            return
        if not word[0].isalpha() or not word[-1].isalpha():
            return
        key = word.lower()
        spelling, score, taboo = words.get(key, (word, weight, False))
        words[key] = (
            word if weight > score else spelling,
            max(weight, score),
            blocked or taboo,
        )

    for region in REGIONS:
        with zipfile.ZipFile(source(region + ".zip")) as z:
            (readme,) = (n for n in z.namelist() if n.startswith("README"))
            notice = (
                z.read(readme)
                .decode()
                .split("COPYRIGHT, SOURCES, and CREDITS:")[1]
                .split("Build Date:")[0]
                .strip()
            )
            if notices.setdefault("SCOWL 2026.02.25", notice) != notice:
                raise ValueError(f"Different SCOWL notice for {region}")
            for word, blocked in forms(z):
                # SCOWL 70 contains rarer homographs and abbreviations. Use
                # the standard edition for short, easily confused spellings.
                large = region.endswith("-large")
                if not large or len(word) >= 5:
                    add(word, 25 if large else 65, blocked)
        counts[region] = len(words)
    for name in ["dicts.tar.gz", "models.tar.gz"]:
        with tarfile.open(source(name), "r|gz") as tar:
            for entry in tar:
                if not entry.isfile():
                    continue
                path = entry.name.split("/", 1)[1]
                parts = path.split("/")
                if name == "dicts.tar.gz":
                    if (
                        len(parts) < 3
                        or parts[0] != "dictionaries"
                        or parts[1] not in PACKAGES
                    ):
                        continue
                    if parts[2] == "LICENSE":
                        notices["CSpell " + parts[1]] = read_text(tar, entry).strip()
                    elif (
                        parts[2] == "dict"
                        and path.endswith(".txt")
                        and parts[-1] != "exclude-words.txt"
                    ):
                        for line in read_text(tar, entry).splitlines():
                            if len(line) >= 3 and (
                                parts[1] != "companies" or not line.isupper()
                            ):
                                add(line, 65)
                elif path == "LICENSE":
                    notices["models.dev"] = read_text(tar, entry).strip()
                elif path.startswith(("providers/", "labs/")) and path.endswith(
                    ".toml"
                ):
                    title = tomllib.loads(read_text(tar, entry)).get("name", "")
                    for token in title.split():
                        if len(token) >= 3:
                            add(token, 65)
        counts[name] = len(words)
    archive = context.URL.rsplit("/", 1)[1]
    for word in context.capitalized_forms(source(archive).read_bytes()):
        add(word, 25)
    counts[archive] = len(words)
    current = DATA / "current-english.txt"
    for line in current.read_text().splitlines():
        if line and not line.startswith("#"):
            add(line, 65)
    counts[current.name] = len(words)
    if len(notices) != len(PACKAGES) + 2:
        raise ValueError("Missing English vocabulary license notices")
    notice_path = ENGINE / "licenses/English-Supplement-NOTICE"
    notice_path.write_text(
        "FUMO English vocabulary derived from the following sources.\n\n"
        + "\n\n".join(f"{name}\n\n{text}" for name, text in sorted(notices.items()))
        + "\n"
    )
    target = DATA / "supplement_en.dict"
    with target.open("wb") as out:
        out.write(b"FUMOLX02" + struct.pack(">I", len(words)))
        for _, (word, weight, blocked) in sorted(words.items()):
            raw = word.encode()
            out.write(struct.pack(">HBB", len(raw), weight, blocked) + raw + b"\0\0")
    receipt = {
        "sources": [{"url": url, "sha256": sha256} for url, sha256 in SOURCES.values()],
        "cspell_packages": sorted(PACKAGES),
        "project_vocabulary": {"file": current.name, "sha256": sha(current)},
        "cumulative_spellings": counts,
        "corpus": {
            "generator": "utils/import_english_context.py",
            "policy": "Capitalized in at least three distinct training sentences away from sentence starts with 90% agreement",
            "notice": "ime-engine/licenses/English-Context-NOTICE",
        },
        "license": "SCOWL permissive notices, Ispell BSD-style affixes, MIT CSpell and models.dev, CC0 Tatoeba",
        "notice": "ime-engine/licenses/" + notice_path.name,
        "notice_sha256": sha(notice_path),
        "generator": "utils/import_english.py",
        "output": target.name,
        "output_sha256": sha(target),
    }
    (DATA / "supplement-en-sources.json").write_text(
        json.dumps(receipt, indent=2) + "\n"
    )
    print(counts)


if __name__ == "__main__":
    main()
