"""Offline tests for the English continuation data and import boundary."""

import bz2
import hashlib
import json
import unittest

from english_chat_eval import targets
from import_english_context import (
    DATA,
    DIALOGUE_DIGEST,
    DIALOGUE_URL,
    DIGEST,
    ROOT,
    URL,
    VOICE_FILES,
    VOICE_ROOT,
    blend,
    capitalized_forms,
    dialogue_counts,
    generate,
    partition,
    phrases,
    sentences,
    voice_counts,
)


class EnglishContextTest(unittest.TestCase):
    def test_dialogue_counts_independent_conversations_across_turns(self):
        training, held = [], []
        for text, reserved, _ in partition(
            (f"On our way. On our way! {i}" for i in range(1500)), set()
        ):
            (held if reserved else training).append({"content": text})
        self.assertTrue(held)
        # Repeats within a conversation, case variants across conversations,
        # held-out messages and duplicates of earlier sources add no votes.
        duplicate = {"content": training[0]["content"].upper()}
        examples = [training[:2], [duplicate], held, [training[2]], [training[3]]]
        self.assertFalse(list(dialogue_counts(examples, set())))
        examples.append([training[4]])
        self.assertEqual(
            dict(dialogue_counts(examples, set())),
            {("on", "our"): 2, ("our", "way"): 2, ("on", "our", "way"): 2},
        )
        seen = set()
        list(partition([training[4]["content"]], seen))
        self.assertFalse(list(dialogue_counts(examples, seen)))
        many = [[message] for message in training]
        self.assertEqual(set(dict(dialogue_counts(many, set())).values()), {16})

    def test_dialogue_does_not_join_turns(self):
        turns = [
            [{"content": f"Hello {i}"}, {"content": f"friend {i}"}] for i in range(32)
        ]
        self.assertFalse(list(dialogue_counts(turns, set())))

    def test_chat_eval_keeps_turns_independent(self):
        conversations = [
            [{"content": "How are you?"}, {"content": "I'm good. Thanks!"}],
            [{"content": "  how are YOU?"}, {"content": "I’m good. Thanks!"}],
        ]
        self.assertEqual(
            list(targets(conversations)),
            ["how\tare", "how are\tyou", "i'm\tgood"],
        )

    def test_mixed_sources_keep_word_boundaries_and_exclude_reserved_text(self):
        lines = [f"Please try again. Please try again! {n}" for n in range(300)]
        training, held = [], []
        for text, validate, _ in partition(lines, set()):
            (held if validate else training).append(text)
        self.assertTrue(held)
        seen = set()
        list(partition(training[:1], seen))
        examples = training[:3] + [training[2].upper()] + held[:1]
        evaluation = []
        rows = dict(
            voice_counts(examples, seen, encyclopedic=False, evaluation=evaluation)
        )
        self.assertEqual(
            rows,
            {
                ("please", "try"): 2,
                ("try", "again"): 2,
                ("please", "try", "again"): 2,
            },
        )
        self.assertEqual(evaluation, ["please\ttry", "please try\tagain"] * 2)
        self.assertEqual(
            list(voice_counts(examples, seen, encyclopedic=False, evaluation=[])), []
        )
        # The secondary corpus needs more support. Both repeated phrases
        # in a single example count as just one piece of evidence.
        formal = dict(
            voice_counts(training[:16], set(), encyclopedic=True, evaluation=[])
        )
        self.assertEqual(set(formal.values()), {3})
        self.assertFalse(
            list(voice_counts(training[:7], set(), encyclopedic=True, evaluation=[]))
        )
        self.assertEqual(
            blend("a Name\t6\n", [(("a", "name"), 3), (("a", "new", "word"), 2)]),
            "a Name\t9\na new word\t2\n",
        )

    def test_names_require_independent_noninitial_training_examples(self):
        def archive(texts):
            return bz2.compress(
                "".join(
                    f"{i}\teng\t{text}\tauthor\n" for i, text in enumerate(texts)
                ).encode()
            )

        training, validation = [], []
        for text, held_out in sentences(
            archive(
                [
                    f"Initial visits Someone and Someone. First sees NASA at {i}"
                    for i in range(200)
                ]
            )
        ):
            (validation if held_out else training).append(text)
        self.assertTrue(validation)
        examples = training[:2] + [training[0].upper()] + validation
        self.assertEqual(list(capitalized_forms(archive(examples))), [])
        examples.append(training[2])
        self.assertEqual(
            list(capitalized_forms(archive(examples))), ["NASA", "Someone"]
        )
        examples.append(training[3].lower())
        self.assertEqual(list(capitalized_forms(archive(examples))), [])

    def test_shipped_counts_match_pinned_receipt(self):
        receipt = json.loads((DATA / "english-context.json").read_text())
        self.assertEqual(receipt["sha256"], DIGEST)
        self.assertEqual(receipt["source"], URL)
        self.assertEqual(receipt["license"], "CC0-1.0")
        self.assertEqual(receipt["common_voice"]["root"], VOICE_ROOT)
        self.assertEqual(receipt["common_voice"]["files"], VOICE_FILES)
        self.assertEqual(receipt["dialogue"]["source"], DIALOGUE_URL)
        self.assertEqual(receipt["dialogue"]["sha256"], DIALOGUE_DIGEST)
        self.assertEqual(receipt["dialogue"]["license"], "Apache-2.0")
        self.assertEqual(receipt["dialogue"]["conversations"], 13995)
        self.assertTrue((ROOT / receipt["notice"]).is_file())
        data = (DATA / receipt["output"]).read_bytes()
        self.assertEqual(hashlib.sha256(data).hexdigest(), receipt["output_sha256"])
        self.assertEqual(data.count(b"\n"), receipt["links_before_dictionary_lookup"])

    def test_counts_use_independent_sentences_and_stop_at_punctuation(self):
        self.assertEqual(
            list(phrases("we're here. next? well-known")),
            [["we're", "here"], ["next"], ["well-known"]],
        )

        def archive(texts):
            return bz2.compress(
                "".join(
                    f"{i}\teng\t{text}\twriter\n" for i, text in enumerate(texts)
                ).encode()
            )

        # Find training and evaluation examples without relying on a specific hash.
        examples = [f"we’re here now. example {n}" for n in range(100)]
        training, validation = [], []
        for text in examples:
            _, held_out, _ = generate(archive([text]))
            (validation if held_out else training).append(text)
        first, second = training[:2]
        table, held_out, unique = generate(
            archive([first, first.upper().replace("’", "'"), second, validation[0]])
        )
        self.assertEqual(unique, 3)
        self.assertCountEqual(
            table.splitlines(), ["we're here\t2", "here now\t2", "we're here now\t2"]
        )
        self.assertEqual(held_out, ["we're\there", "we're here\tnow"])
        samples = []
        self.assertEqual(
            generate(
                archive([first, second, validation[0].upper(), validation[0]]),
                case_samples=samples,
            ),
            (table, held_out, unique),
        )
        self.assertEqual(samples, ["WE'RE\tHERE", "WE'RE HERE\tNOW"])
        table, _, _ = generate(archive(["me too. me too."]))
        self.assertEqual(table, "")

        training = []
        for i in range(100):
            text = f"we visited New York yesterday. number {i}"
            if not generate(archive([text]))[1]:
                training.append(text)
        table, _, _ = generate(archive(training[:5]))
        self.assertIn("visited New\t5", table.splitlines())
        self.assertIn("New York\t5", table.splitlines())
        # The extra lowercase occurrence drops agreement below 90%.
        table, _, _ = generate(archive(training[:5] + [training[5].lower()]))
        self.assertIn("new york\t6", table.splitlines())
