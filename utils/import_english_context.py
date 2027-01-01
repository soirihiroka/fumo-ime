"""Build English continuation counts from pinned sentences and dialogue."""

import argparse
import bz2
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import re
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "ime-engine/target/vocab"
DATA = ROOT / "ime-engine/data/latin"
URL = "https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences_CC0.tsv.bz2"
DIGEST = "5f618742ccf2485934b2f56573d6b4f61bc7a6ccc6e87e0c12ddb6a47f554cfa"
DIALOGUE_REVISION = "7d0fc8907a2fb3031aafa4ffce2076ba104864b7"
DIALOGUE_ROOT = (
    "https://huggingface.co/datasets/AIMadeSimpleResearch/simple-everyday-conversations"
)
DIALOGUE_FILE = "train-00000-of-00001.parquet"
DIALOGUE_DIGEST = "9ab227b784e6ef79f8560efbd214aaa7c6973c9746c1ab9a58ccc0f46d9abbb7"
DIALOGUE_URL = f"{DIALOGUE_ROOT}/resolve/{DIALOGUE_REVISION}/data/{DIALOGUE_FILE}"
TOKEN = re.compile(r"[^\W\d_]+(?:['-][^\W\d_]+)*|[^\s]")
VOICE_REVISION = "1617e7b20ac5c8a45b22326bf7e4f7956967cd1a"
VOICE_ROOT = f"https://raw.githubusercontent.com/common-voice/common-voice/{VOICE_REVISION}/server/data/en/"
VOICE_FILES = {
    "LICENSE": "bf474cdfd02e162603358e4e3615182018cad27593d2bf5e75ca13e4a5a6af0c",
    "sentence-collector.txt": "31ac8e200449ebd7aee4a8c6bd16d4dafd076cf11f7c3efe1035f0283712d136",
    "wiki.en.txt": "438e55e8bc91dfa6cbe098a7233702c6b177c5ae07137a01d66b9c75c9789ae5",
    "wiki.en.rerun-2021-11.txt": "16647e64ba4124ccfeb7061e88ffb53261a16a15b7c4abcd2122b168b9f29639",
}


def dialogue_source():
    import duckdb

    path = CACHE / ("dialog-" + DIALOGUE_FILE)
    data = (
        path.read_bytes()
        if path.exists()
        else urllib.request.urlopen(DIALOGUE_URL, timeout=90).read()
    )
    if hashlib.sha256(data).hexdigest() != DIALOGUE_DIGEST:
        raise ValueError("Unexpected dialogue training split digest")
    if not path.exists():
        path.write_bytes(data)
    rows = duckdb.read_parquet(str(path)).project("messages").fetchall()
    return [messages for (messages,) in rows]


def voice_source(name):
    path = CACHE / ("mo-" + name)
    if not path.exists():
        raw = urllib.request.urlopen(VOICE_ROOT + name, timeout=90).read()
        if hashlib.sha256(raw).hexdigest() != VOICE_FILES[name]:
            raise ValueError(f"Unexpected Common Voice digest for {name}")
        path.write_bytes(raw)
    with path.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != VOICE_FILES[name]:
            raise ValueError(f"Unexpected Common Voice digest for {name}")
    return path


def phrases(text):
    """Emit uninterrupted word runs. Punctuation prevents a cross-sentence link."""
    words = []
    for token in TOKEN.findall(text):
        if token[0].isalpha():
            words.append(token)
        elif words:
            yield words
            words = []
    if words:
        yield words


def originals(raw):
    for line in bz2.decompress(raw).decode().splitlines():
        _, language, text, _ = line.split("\t")
        if language != "eng":
            raise ValueError("Expected the English CC0 export")
        yield text


def partition(lines, seen):
    """Deduplicate across sources and keep each sentence on just one side."""
    for line in lines:
        original = " ".join(line.replace("’", "'").split())
        digest = hashlib.sha256(original.lower().encode()).digest()[:16]
        if digest in seen:
            continue
        seen.add(digest)
        yield original, int.from_bytes(digest[:4], "big") % 20 == 0, digest


def sentences(raw):
    """Share the exact training split between the lexicon and continuation model."""
    for text, validate, _ in partition(originals(raw), set()):
        yield text, validate


def voice_counts(lines, seen, *, encyclopedic, evaluation):
    # The larger source has millions of singleton sequences. Pack up to
    # three word IDs into one Python integer while counting them, then
    # materialize strings only for sequences with independent support.
    bits = 20
    ids = {}
    counts = Counter()
    for sentence, held_out, digest in partition(lines, seen):
        if held_out and encyclopedic and int.from_bytes(digest[4:6], "big") % 24:
            continue  # Subsample the audit only. Never train on these rows.
        observed = set()
        for run in phrases(sentence.lower()):
            if held_out:
                for i in range(1, len(run)):
                    evaluation.append(" ".join(run[max(0, i - 2) : i]) + "\t" + run[i])
                continue
            first = last = 0
            for word in run:
                current = ids.setdefault(word, len(ids) + 1)
                if last:
                    pair = (last << bits) | current
                    observed.add(pair)
                    if first:
                        observed.add((first << (bits * 2)) | pair)
                first, last = last, current
        counts.update(observed)
    if len(ids) >= 1 << bits:
        raise ValueError("Increase the word ID width before updating this corpus")
    words = ["", *ids]
    for packed, n in counts.items():
        if n < (8 if encyclopedic else 2):
            continue
        first, pair = divmod(packed, 1 << (bits * 2))
        last, target = divmod(pair, 1 << bits)
        key = (words[last], words[target])
        if first:
            key = (words[first], *key)
        # Keep the much larger encyclopedic source from overwhelming
        # conversational data. Scale support before the runtime log encoding.
        yield key, 1 + math.isqrt(n // 4) if encyclopedic else n


def dialogue_counts(conversations, seen):
    # Repeated questions and answers in one conversation are correlated.
    # Count the conversation once even when both speakers repeat a phrase.
    counts = Counter()
    for messages in conversations:
        observed = set()
        lines = (message["content"] for message in messages)
        for text, held_out, _ in partition(lines, seen):
            if held_out:
                continue
            for run in phrases(text.lower()):
                for size in (2, 3):
                    observed.update(zip(*(run[i:] for i in range(size))))
        counts.update(observed)
    for key, n in counts.items():
        # Compress and cap support so frequent synthetic templates cannot
        # overwhelm well-established phrases from human-written text.
        if n >= 4:
            yield key, min(16, 1 + math.isqrt(n // 4))


def blend(table, extra):
    # Retain case learned from the conversational corpus. A large number of
    # titles and headings is weak evidence for recasing ordinary typed text.
    totals = Counter()
    spelling = {}
    for row in table.splitlines():
        phrase, count = row.split("\t")
        key = tuple(phrase.lower().split())
        totals[key] = int(count)
        if phrase != phrase.lower():
            spelling[key] = phrase
    for key, count in extra:
        totals[key] += count
    return "".join(
        f"{spelling.get(key, ' '.join(key))}\t{n}\n"
        for key, n in sorted(totals.items())
    )


def capitalized_forms(raw):
    """Count names and initialisms away from sentence-initial shift."""
    counts = Counter()
    totals = Counter()
    for original, validate in sentences(raw):
        if validate:
            continue
        tokens = {
            word
            for run in phrases(original)
            for word in run[1:]
            if len(word) >= 3 and word.isalpha()
        }
        counts.update(tokens)
        # Two forms in one sentence are conflicting evidence. Give both
        # one vote, regardless of how many times each one occurs.
        totals.update(word.lower() for word in tokens)
    for word, n in sorted(counts.items()):
        if word[0].isupper() and n >= 3 and 10 * n >= 9 * totals[word.lower()]:
            yield word


def generate(raw, *, case_samples=None):
    counts = Counter()
    spellings = Counter()
    preceding = Counter()
    held_out = []
    unique = 0
    for original, validate in sentences(raw):
        unique += 1
        text = original.lower()
        if validate and case_samples is not None:
            # Ignore sentence starts. The host handles the first shift.
            for words in phrases(original):
                for i in range(1, len(words)):
                    if words[i].isascii() and words[i].isalpha():
                        context = " ".join(words[max(i - 2, 0) : i])
                        case_samples.append(context + "\t" + words[i])
        if not validate:
            # Count each cased continuation at most once per sentence,
            # independently of the folded language-model count.
            spellings.update(
                {
                    (left.lower(), right)
                    for words in phrases(original)
                    for left, right in zip(words, words[1:])
                    if right != right.lower()
                }
            )
            preceding.update(
                {
                    (words[i - 1], words[i])
                    for words in phrases(original)
                    for i in range(2, len(words))
                    if words[i] != words[i].lower()
                }
            )
        observed = set()
        for words in phrases(text):
            for i in range(1, len(words)):
                context = words[max(i - 2, 0) : i]
                if validate:
                    held_out.append(" ".join(context) + "\t" + words[i])
                else:
                    observed.add(tuple(words[i - 1 : i + 1]))
                    if i >= 2:
                        observed.add(tuple(words[i - 2 : i + 1]))
        counts.update(observed)
    # Require independent evidence for a link, including both context lengths.
    rows = [(words, n) for words, n in sorted(counts.items()) if n >= 2]
    # Retain case on a pair's second token only with strong agreement.
    # A tie or conflicting forms in the same sentences supply no preference.
    preferred = {}
    for (left, right), n in spellings.items():
        pair = (left, right.lower())
        if n >= 5 and 10 * n >= 9 * counts[pair]:
            preferred[pair] = (left, right) if pair not in preferred else pair
    totals = Counter()
    for (left, right), n in preceding.items():
        totals[left.lower(), right] += n
    for (left, right), n in preceding.items():
        pair = (left.lower(), right.lower())
        if (
            preferred.get(pair) == (pair[0], right)
            and n >= 5
            and 10 * n >= 9 * totals[pair[0], right]
        ):
            preferred[pair] = (left, right)
    table = "".join(
        f"{' '.join(preferred.get(words, words))}\t{n}\n" for words, n in rows
    )
    return table, held_out, unique


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, default=CACHE / URL.rsplit("/", 1)[1])
    args = parser.parse_args()
    CACHE.mkdir(parents=True, exist_ok=True)
    raw = (
        args.archive.read_bytes()
        if args.archive.exists()
        else urllib.request.urlopen(URL, timeout=60).read()
    )
    if hashlib.sha256(raw).hexdigest() != DIGEST:
        raise ValueError(
            "Unexpected corpus revision. Review and pin the new CC0 export before refreshing."
        )
    if not args.archive.exists():
        args.archive.write_bytes(raw)
    dialogue = dialogue_source()
    case_samples = []
    table, validation, unique = generate(raw, case_samples=case_samples)
    voice_source("LICENSE")
    seen = {digest for _, _, digest in partition(originals(raw), set())}
    stats = {}

    def extra():
        for source, names in [
            ("spoken", ["sentence-collector.txt"]),
            ("wiki", ["wiki.en.txt", "wiki.en.rerun-2021-11.txt"]),
        ]:

            def lines():
                for name in names:
                    with voice_source(name).open(encoding="utf-8") as stream:
                        yield from stream

            start = len(seen)
            evaluation = []
            yield from voice_counts(
                lines(), seen, encyclopedic=source == "wiki", evaluation=evaluation
            )
            stats[source] = {
                "sentences": len(seen) - start,
                "evaluation_targets": len(evaluation),
            }
            (CACHE / f"{source}-eval.tsv").write_text("\n".join(evaluation) + "\n")
        yield from dialogue_counts(dialogue, seen)

    table = blend(table, extra())
    target = DATA / "english-context.tsv"
    target.write_bytes(table.encode())
    (CACHE / "english-held-out.tsv").write_text("\n".join(validation) + "\n")
    (CACHE / "english-case-held-out.tsv").write_text("\n".join(case_samples) + "\n")
    receipt = {
        "source": URL,
        "sha256": DIGEST,
        "license": "CC0-1.0",
        "license_declaration": "https://tatoeba.org/en/downloads",
        "notice": "ime-engine/licenses/English-Context-NOTICE",
        "generator": "utils/import_english_context.py",
        "normalized_sentences": unique,
        "held_out_predictions": len(validation),
        "dialogue": {
            "source": DIALOGUE_URL,
            "source_card": f"{DIALOGUE_ROOT}/blob/{DIALOGUE_REVISION}/README.md",
            "sha256": DIALOGUE_DIGEST,
            "license": "Apache-2.0",
            "conversations": len(dialogue),
            "policy": "Training split only. One vote per conversation after message deduplication and holdout. At least 4 votes, weighted by min(16, 1 + floor(sqrt(n / 4))).",
        },
        "common_voice": {
            "root": VOICE_ROOT,
            "files": VOICE_FILES,
            "sources": stats,
            "license": "CC0-1.0",
            "policy": "Add community counts >=2 and 1 + floor(sqrt(n / 4)) for encyclopedic counts >=8. Deduplicate sentences across sources.",
        },
        "case_policy": "Pair target retains case with at least 5 training sentences and 90% agreement. Preserve both forms with 90% pair support excluding initial capitals.",
        "output": target.name,
        "output_sha256": hashlib.sha256(table.encode()).hexdigest(),
        "links_before_dictionary_lookup": table.count("\n"),
    }
    (DATA / "english-context.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(receipt)


if __name__ == "__main__":
    main()
