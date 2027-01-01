"""Offline capture fences; never calls adb or requires a connected device."""

import io
import unittest

from PIL import Image, ImageDraw

from capture_small_tablet_portrait import (
    PROFILES,
    inspect_ime_hierarchy,
    inspect_png,
    same_ime,
)


class TabletCaptureFenceTest(unittest.TestCase):
    @staticmethod
    def fixture(size=(1600, 2560), top=1890, width=130, count=10):
        image = Image.new("RGB", size)
        draw = ImageDraw.Draw(image)
        for index in range(count):
            left = 37 + index * 155
            draw.rectangle((left, top, left + width - 1, top + 108), fill=(43, 42, 34))
        output = io.BytesIO()
        image.save(output, format="PNG")
        return output.getvalue()

    def test_accepts_new_50dp_bottom_and_reports_actual_position(self):
        result = inspect_png(self.fixture())
        self.assertTrue(result["validSettledCapture"])
        self.assertEqual(result["expectedRowTop"], 1890)
        self.assertEqual(result["firstRowFillBounds"][0], [37, 1890, 130, 109])

    def test_rejects_previous_44dp_bottom_frame(self):
        self.assertFalse(inspect_png(self.fixture(top=1905))["validSettledCapture"])

    def test_rejects_previous_landscape_compositor_frame(self):
        self.assertFalse(
            inspect_png(self.fixture(size=(2560, 1600)))["validSettledCapture"]
        )

    def test_rejects_stretched_keys_even_with_correct_portrait_size(self):
        self.assertFalse(inspect_png(self.fixture(width=140))["validSettledCapture"])

    def test_rejects_missing_key_even_with_correct_size_and_position(self):
        self.assertFalse(inspect_png(self.fixture(count=9))["validSettledCapture"])

    def test_all_six_profiles_accept_correct_dimensions_and_reject_old_bottom_space(
        self,
    ):
        for profile, (
            pw,
            ph,
            dpi,
            rotation,
            x,
            top,
            width,
            height,
            last_x,
        ) in PROFILES.items():
            size = (ph, pw) if rotation else (pw, ph)
            pitch = (
                155 if profile == "small-tablet-portrait" else width + 10 * dpi / 160
            )
            positions = [x + i * pitch for i in range(5)] + [
                last_x - (4 - i) * pitch for i in range(5)
            ]
            for shift, expected in [
                (0, True),
                ((10 if dpi == 480 else 6) * dpi / 160, False),
            ]:
                with self.subTest(profile=profile, shift=shift):
                    image = Image.new("RGB", size)
                    draw = ImageDraw.Draw(image)
                    for left in positions:
                        draw.rectangle(
                            (
                                left,
                                top + shift,
                                left + width - 1,
                                top + shift + height - 1,
                            ),
                            fill=(43, 42, 34),
                        )
                    output = io.BytesIO()
                    image.save(output, format="PNG")
                    self.assertEqual(
                        inspect_png(output.getvalue(), profile=profile)[
                            "validSettledCapture"
                        ],
                        expected,
                    )


class TabletImeIdentityTest(unittest.TestCase):
    package = "org.furrysoftwarefoundation.fumokeyboard"

    def keys(self, package):
        return "".join(
            f'<node package="{package}" text="{key}"/>' for key in "QWERTYUIOP"
        )

    def test_all_windows_finds_native_children_beneath_platform_parent(self):
        xml = (
            '<displays><display id="0"><window type="TYPE_APPLICATION"><hierarchy/></window>'
            '<window type="TYPE_INPUT_METHOD"><hierarchy><node package="android">'
            + self.keys(self.package)
            + "</node></hierarchy></window></display></displays>"
        )
        self.assertTrue(inspect_ime_hierarchy(xml, self.package)["valid"])

    def test_active_editor_only_dump_cannot_prove_keyboard_identity(self):
        xml = '<hierarchy><node package="external.editor"/></hierarchy>'
        self.assertFalse(inspect_ime_hierarchy(xml, self.package)["valid"])

    def test_fumo_application_preview_cannot_masquerade_as_input_method(self):
        xml = (
            '<displays><display id="0"><window type="TYPE_APPLICATION">'
            + self.keys(self.package)
            + '</window><window type="TYPE_INPUT_METHOD">'
            + self.keys("com.google.android.inputmethod.latin")
            + "</window></display></displays>"
        )
        self.assertFalse(inspect_ime_hierarchy(xml, self.package)["valid"])

    def test_keyboard_on_another_display_cannot_prove_default_display_identity(self):
        xml = (
            '<displays><display id="1"><window type="TYPE_INPUT_METHOD">'
            + self.keys(self.package)
            + '</window></display><display id="0"/></displays>'
        )
        self.assertFalse(inspect_ime_hierarchy(xml, self.package)["valid"])

    def test_method_aliases_match_but_fallback_does_not(self):
        self.assertTrue(
            same_ime(
                self.package + "/.ime.FumoInputMethodService",
                self.package + "/" + self.package + ".ime.FumoInputMethodService",
            )
        )
        self.assertFalse(
            same_ime(
                "com.google.android.inputmethod.latin/.LatinIME",
                self.package + "/.ime.FumoInputMethodService",
            )
        )


if __name__ == "__main__":
    unittest.main()
