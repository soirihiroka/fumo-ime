"""Visibility evidence must reject an invisible keyboard despite valid bounds."""

import io
import unittest

from PIL import Image, ImageDraw
from audit_surface_lifecycle import inspect_surface_pixels


class SurfaceVisibilityTest(unittest.TestCase):
    state = "size=600x400 origin=0,400 holder=true pending=0"

    def image(self, background=0, ink=None, toolbar=False):
        image = Image.new("RGB", (600, 800), background)
        draw = ImageDraw.Draw(image)
        if toolbar:
            draw.rectangle((0, 400, 599, 450), fill="white")
            draw.rectangle((280, 780, 320, 790), fill="white")
        if ink is not None:
            for row in (500, 600):
                for x in range(25, 600, 60):
                    draw.rectangle((x, row, x + 10, row + 16), fill=ink)
        output = io.BytesIO()
        image.save(output, format="PNG")
        return output.getvalue()

    def test_uniform_black_and_transparent_background_are_rejected(self):
        for color in (0, 32, 245, 255):
            self.assertFalse(
                inspect_surface_pixels(self.image(color), self.state)["visible"]
            )

    def test_toolbar_and_navigation_ink_cannot_mask_missing_keys(self):
        self.assertFalse(
            inspect_surface_pixels(self.image(toolbar=True), self.state)["visible"]
        )

    def test_light_and_dark_keyboard_ink_are_visible(self):
        for background, ink in ((245, 20), (25, 235)):
            self.assertTrue(
                inspect_surface_pixels(self.image(background, ink), self.state)[
                    "visible"
                ]
            )

    def test_missing_or_offscreen_bounds_do_not_pass(self):
        for state in (
            "holder=true",
            "size=600x400 origin=0,600",
            "size=600x400 origin=-10,400",
        ):
            self.assertFalse(
                inspect_surface_pixels(self.image(25, 235), state)["visible"]
            )


if __name__ == "__main__":
    unittest.main()
