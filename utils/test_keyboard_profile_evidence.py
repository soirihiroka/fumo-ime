"""Evidence integrity checks: do not turn mixed or incomplete frames into FPS."""

import unittest
from analyze_keyboard_profile import (
    counter_frames,
    presentation_intervals,
    startup_summary,
)


class PresentationEvidenceTest(unittest.TestCase):
    def record(self, timestamp, **values):
        names = {
            "id": "FrameId",
            "present": "PresentNs",
            "lateness": "ExpectedToPresentNs",
            "surface": "SurfaceId",
            "profileHash": "ProfileHash",
            "layoutInstance": "LayoutInstance",
            "keyboard": "Keyboard",
        }
        return [
            {
                "kind": "counter",
                "name": "FumoEgl" + names[key],
                "ts": str(timestamp + i),
                "value": str(value),
            }
            for i, (key, value) in enumerate(values.items())
        ]

    def test_resolved_frame_retains_its_surface_profile_and_expected_timestamp(self):
        rows = self.record(
            100,
            id=12,
            present=1000,
            lateness=20,
            surface=5,
            profileHash=42,
            layoutInstance=3,
            keyboard=1,
        )
        self.assertEqual(
            [
                {
                    "id": 12,
                    "present": 1000,
                    "expected": 980,
                    "surface": 5,
                    "profileHash": 42,
                    "layoutInstance": 3,
                    "keyboard": 1,
                }
            ],
            counter_frames(rows),
        )

    def test_partial_identity_cannot_silently_become_legacy_or_complete_evidence(self):
        rows = self.record(100, id=12, present=1000, lateness=20, surface=5)
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            counter_frames(rows)

    def test_missing_or_unpaired_counter_is_rejected(self):
        rows = self.record(100, id=12, present=1000, lateness=20)
        rows[-1]["ts"] = "2000000"
        with self.assertRaisesRegex(ValueError, "unpaired"):
            counter_frames(rows)
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            counter_frames(rows[:-1])

    def test_surface_recreation_frame_id_restart_does_not_create_fake_intervals(self):
        frames = [
            {"surface": s, "id": i, "present": t}
            for s, i, t in [(1, 1, 100), (2, 1, 300), (1, 2, 117), (2, 2, 317)]
        ]
        self.assertEqual([17, 17], presentation_intervals(frames))

    def test_duplicate_or_reversed_actual_presentations_are_rejected(self):
        for next_id, next_time in [(1, 117), (2, 90)]:
            with self.assertRaisesRegex(ValueError, "Duplicate or non-monotonic"):
                presentation_intervals(
                    [
                        {"surface": 1, "id": 1, "present": 100},
                        {"surface": 1, "id": next_id, "present": next_time},
                    ]
                )

    def test_older_capture_remains_explicitly_without_profile_identity(self):
        frames = counter_frames(self.record(100, id=12, present=1000, lateness=20))
        self.assertEqual("legacy-counter", frames[0]["surface"])
        self.assertNotIn("profileHash", frames[0])

    def test_one_counter_record_cannot_mix_processes(self):
        rows = self.record(100, id=12, present=1000, lateness=20)
        for row in rows:
            row["pid"] = "3"
        rows[-1]["pid"] = "4"
        with self.assertRaisesRegex(ValueError, "unpaired"):
            counter_frames(rows)


class StartupEvidenceTest(unittest.TestCase):
    def sample(self, **changes):
        row = dict(
            cohort="cold_process",
            requestId="1",
            showRequestNs="1000",
            firstInsetsNs="1500",
            animationStartNs="1500",
            animationEndNs="2000",
            noAnimationSettledNs="0",
            firstKeysObservedNs="2100",
            imePid="42",
            driverPid="3",
            editorPid="4",
            profileId="en_US:qwerty",
            profileHash="7",
        )
        row.update(changes)
        return row

    def service(self, ts=1010):
        return {
            "kind": "slice",
            "name": "serviceCreate: FumoInputMethodService",
            "pid": "42",
            "ts": str(ts),
            "value": "10",
            "track": "9",
        }

    def frame(self, **changes):
        frame = dict(
            pid=42,
            keyboard=1,
            profileHash=7,
            submitted=1020,
            present=1050,
            expected=1010,
            id=333,
            surface=1,
            layoutInstance=1,
        )
        frame.update(changes)
        return frame

    def test_only_requested_profile_submitted_after_show_counts_as_first_presentation(
        self,
    ):
        frames = [
            self.frame(id=1, profileHash=8, present=1002),
            self.frame(id=2, keyboard=0, present=1003),
            self.frame(id=3, submitted=999, present=1004),
            self.frame(id=4, pid=43, present=1005),
            self.frame(),
        ]
        summary = startup_summary([self.sample()], [self.service()], 0, frames)
        result = summary["cohorts"][0]
        self.assertTrue(summary["allCohortsValid"])
        self.assertEqual(333, result["firstPresentation"]["id"])
        self.assertEqual(0.00005, result["requestToFirstPresentationMs"])
        self.assertEqual(0.001, result["requestToAnimationEndMs"])
        self.assertIsNone(result["requestToNoAnimationSettledMs"])

    def test_prebound_service_is_not_reported_as_valid_cold_start(self):
        result = startup_summary(
            [self.sample()], [self.service(ts=990)], 0, [self.frame()]
        )
        self.assertFalse(result["allCohortsValid"])
        self.assertIn("prebound", result["cohorts"][0]["validationErrors"][0])

    def test_insets_or_accessibility_alone_cannot_prove_native_presentation(self):
        result = startup_summary(
            [self.sample()], [self.service()], 0, [self.frame(profileHash=8)]
        )
        self.assertFalse(result["allCohortsValid"])
        self.assertIsNone(result["cohorts"][0]["requestToFirstPresentationMs"])

    def test_no_animation_fence_stays_separate_and_resident_restart_is_rejected(self):
        samples = [
            self.sample(),
            self.sample(
                cohort="warm_service",
                requestId="2",
                imePid="43",
                showRequestNs="3000",
                firstInsetsNs="3500",
                animationStartNs="0",
                animationEndNs="0",
                noAnimationSettledNs="4000",
                firstKeysObservedNs="4100",
            ),
        ]
        result = startup_summary(
            samples,
            [self.service()],
            0,
            [self.frame(), self.frame(pid=43, submitted=3020, present=3050)],
        )["cohorts"][1]
        self.assertFalse(result["valid"])
        self.assertIn("restarted", result["validationErrors"][0])
        self.assertIsNone(result["requestToAnimationEndMs"])
        self.assertEqual(0.001, result["requestToNoAnimationSettledMs"])


if __name__ == "__main__":
    unittest.main()
