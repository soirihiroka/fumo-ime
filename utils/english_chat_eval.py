"""Prepare an optional external English prediction audit. No training outputs."""

import hashlib
import urllib.request

from import_english_context import CACHE, phrases

REVISION = "14f543216b9ba42b6b951dc5bd199460d193b162"
URL = (
    "https://huggingface.co/datasets/HuggingFaceTB/everyday-conversations-llama3.1-2k/"
    f"resolve/{REVISION}/data/test_sft-00000-of-00001.parquet"
)
DIGEST = "9a6dd47c31ce940f36ced9eba2a733a0a0035ef514158c68739073e043382adc"


def targets(conversations):
    """Use each distinct message once and stop at punctuation and turn boundaries."""
    seen = set()
    for messages in conversations:
        for message in messages:
            text = " ".join(message["content"].lower().replace("’", "'").split())
            if text in seen:
                continue
            seen.add(text)
            for words in phrases(text):
                for i in range(1, len(words)):
                    yield " ".join(words[max(0, i - 2) : i]) + "\t" + words[i]


def main():
    import duckdb

    CACHE.mkdir(parents=True, exist_ok=True)
    source = CACHE / "chat-test.parquet"
    data = (
        source.read_bytes()
        if source.exists()
        else urllib.request.urlopen(URL, timeout=60).read()
    )
    if hashlib.sha256(data).hexdigest() != DIGEST:
        raise ValueError("Unexpected chat test split digest")
    if not source.exists():
        source.write_bytes(data)
    rows = duckdb.read_parquet(str(source)).project("messages").fetchall()
    evaluation = CACHE / "chat-eval.tsv"
    evaluation.write_text(
        "\n".join(targets(messages for (messages,) in rows)) + "\n", encoding="utf-8"
    )
    print(evaluation)


if __name__ == "__main__":
    main()
