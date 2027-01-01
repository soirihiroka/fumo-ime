#!/usr/bin/env python3
"""Fixed six-recording English SDK diagnostic scoring, never decoder input.

Keep raw output. Normalize reference and hypothesis symmetrically using only
NFC/casefold, Unicode punctuation to spaces, and whitespace collapse. No numeric
expansion, names, lexical replacements, or forced recognition results.
"""

import argparse
import hashlib
import json
from pathlib import Path
import unicodedata

from compare_sdk_replay import distance


NORMALIZATION = "NFC(casefold), Unicode punctuation to spaces, whitespace collapse; no lexical/numeric substitutions"


def normalized(text):
    text = unicodedata.normalize("NFC", text.casefold())
    return " ".join(
        "".join(
            " " if unicodedata.category(c).startswith("P") else c for c in text
        ).split()
    )


def score(fixture_path, corpus_path):
    fixtures = json.loads(fixture_path.read_text())
    corpus = json.loads(corpus_path.read_text())
    if (
        corpus["fixture_manifest_sha256"]
        != hashlib.sha256(fixture_path.read_bytes()).hexdigest()
    ):
        raise ValueError("Capture corpus uses a different frozen fixture manifest")
    records = {clip["row_index"]: clip for clip in corpus["clips"]}
    if set(records) != {clip["row_index"] for clip in fixtures["clips"]}:
        raise ValueError("Corpus must cover every frozen fixture exactly once")
    clips = []
    for fixture in fixtures["clips"]:
        record = records[fixture["row_index"]]
        manifest = json.loads(Path(record["manifest"]).read_text())
        configuration = manifest["configuration"]
        if (
            configuration["audio_source_sha256"] != fixture["wav_sha256"]
            or configuration["clip_samples"] != fixture["frames"]
            or configuration["clip_float32_sha256"] != fixture["float32_sha256"]
        ):
            raise ValueError("Fixture audio was changed or cropped")
        raw = " ".join(manifest["final_texts"])
        reference = normalized(fixture["reference_raw"])
        hypothesis = normalized(raw)
        ref_words, hyp_words = reference.split(), hypothesis.split()
        ref_chars, hyp_chars = reference.replace(" ", ""), hypothesis.replace(" ", "")
        clips.append(
            {
                "row_index": fixture["row_index"],
                "raw_reference": fixture["reference_raw"],
                "raw_hypothesis_lines": manifest["final_texts"],
                "normalized_reference": reference,
                "normalized_hypothesis": hypothesis,
                "word_edits": distance(ref_words, hyp_words),
                "reference_words": len(ref_words),
                "character_edits": distance(ref_chars, hyp_chars),
                "reference_characters": len(ref_chars),
            }
        )
    word_edits = sum(x["word_edits"] for x in clips)
    words = sum(x["reference_words"] for x in clips)
    character_edits = sum(x["character_edits"] for x in clips)
    characters = sum(x["reference_characters"] for x in clips)
    return {
        "scope": "Six-recording diagnostic, four sentence IDs, unknown speaker identities; not a general accuracy estimate",
        "normalization": NORMALIZATION,
        "cer_spaces": "Excluded after the same normalization",
        "references_usage": "Scoring only; never supplied to model, SDK context, or decoder",
        "fixture_manifest_sha256": corpus["fixture_manifest_sha256"],
        "corpus_manifest_sha256": hashlib.sha256(corpus_path.read_bytes()).hexdigest(),
        "word_edits": word_edits,
        "reference_words": words,
        "wer": word_edits / words,
        "character_edits": character_edits,
        "reference_characters": characters,
        "cer": character_edits / characters,
        "clips": clips,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture_manifest", type=Path)
    parser.add_argument("corpus_manifest", type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            score(args.fixture_manifest, args.corpus_manifest),
            indent=2,
            ensure_ascii=False,
        )
    )


if __name__ == "__main__":
    main()
