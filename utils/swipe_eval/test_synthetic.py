import math
import unittest
import synthetic


def layout(density=1):
    return {
        "schema": "fumo.native-gesture-layout.v1",
        "layout_id": "fixture",
        "locale": "en-US",
        "input_scheme": "qwerty",
        "density": density,
        "form": "compact",
        "canvas_width": 400 * density,
        "canvas_height": 180 * density,
        "keys": [
            {
                "key_id": i,
                "code": c,
                "left": (10 + i * 70) * density,
                "right": (65 + i * 70) * density,
                "top": 40 * density,
                "bottom": 100 * density,
            }
            for i, c in enumerate("abtn'")
        ],
    }


class SyntheticGestureTest(unittest.TestCase):
    def test_reproducible_smooth_finite_timed_path_with_real_key_ids(self):
        entry = {"codes": "bat", "text": "bat", "reading": "bat", "frequency": 10}
        a = synthetic.generate(layout(), entry, 41, 5)
        b = synthetic.generate(layout(), entry, 41, 5)
        self.assertEqual(a, b)
        self.assertGreater(len(a["data"]), 8)
        self.assertTrue(all(x["t"] < y["t"] for x, y in zip(a["data"], a["data"][1:])))
        self.assertTrue(
            all(math.isfinite(p[k]) for p in a["data"] for k in ["x", "y", "t"])
        )
        self.assertEqual(a["visited_codes"], "bat")
        self.assertEqual(
            [a["key_geometry"][i]["letter"] for i in a["label_key_ids"]], list("bat")
        )

    def test_repeats_keep_two_ctc_labels_and_add_observable_time(self):
        a = synthetic.generate(layout(), {"codes": "bat", "text": "bat"}, 8, 2)
        b = synthetic.generate(layout(), {"codes": "batt", "text": "batt"}, 8, 2)
        self.assertEqual(b["label_key_ids"][-2:], [2, 2])
        self.assertEqual(len(b["collapsed_visit_key_ids"]), 3)
        self.assertEqual(len(b["motion"]["repeat_modes"]), 1)
        self.assertGreater(b["data"][-1]["t"], 0)
        self.assertNotEqual(a["data"], b["data"])

    def test_word_and_reading_are_not_confused_with_visited_codes(self):
        a = synthetic.generate(
            layout(),
            {"codes": "bat'ta", "text": "文字", "reading": "ばった"},
            7,
            3,
            omit_apostrophe=1.0,
        )
        self.assertEqual(a["text"], "文字")
        self.assertEqual(a["reading"], "ばった")
        self.assertEqual(a["word"], "batta")
        self.assertEqual(a["input_codes"], "bat'ta")

    def test_code_groups_and_synthetic_writer_cohorts_are_split(self):
        for word in ["bat", "ban", "ant", "tab", "tan", "ab", "bb"]:
            a = synthetic.generate(layout(), {"codes": word, "text": word}, 4, 1)
            b = synthetic.generate(layout(3), {"codes": word, "text": word}, 4, 32)
            self.assertEqual(a["split"], b["split"])
            self.assertTrue(a["synthetic_writer"].startswith(a["split"] + ":"))
            self.assertNotEqual(a["id"], b["id"])

    def test_japanese_flick_group_is_not_falsely_used_as_continuous_letters(self):
        flick = layout()
        flick["keys"] = [
            {
                "key_id": 0,
                "code": None,
                "kana_group": "あいうえお",
                "left": 0,
                "right": 80,
                "top": 0,
                "bottom": 80,
            }
        ]
        self.assertIsNone(synthetic.map_codes("あい", flick))

    def test_shifted_geometry_preserves_actual_key_and_same_word_split(self):
        upper = layout()
        for key in upper["keys"]:
            key["code"] = key["code"].upper()
        low = synthetic.generate(layout(), {"codes": "bat", "text": "bat"}, 2, 1)
        high = synthetic.generate(upper, {"codes": "bat", "text": "Bat"}, 2, 1)
        self.assertEqual(high["visited_codes"], "BAT")
        self.assertEqual(high["split"], low["split"])
        self.assertEqual(
            [high["key_geometry"][i]["letter"] for i in high["label_key_ids"]],
            list("BAT"),
        )

    def test_long_path_replays_bounded_native_collector_and_keeps_endpoints(self):
        record = synthetic.generate(
            layout(), {"codes": "bat" * 10, "text": "bat" * 10}, 8, 2
        )
        self.assertGreater(record["original_point_count"], 257)
        self.assertTrue(record["native_compacted"])
        self.assertLessEqual(len(record["data"]), 257)
        self.assertEqual(record["data"][0]["t"], 0)
        self.assertTrue(
            all(a["t"] < b["t"] for a, b in zip(record["data"], record["data"][1:]))
        )


if __name__ == "__main__":
    unittest.main()
