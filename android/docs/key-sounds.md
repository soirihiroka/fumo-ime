# Key sounds and effects

Appearance offers None, Highlight (the existing default), Bounce, Ripple, Glow,
and Sparkle, with tappable preview keys using the IME's actual key grid, native interaction,
and popups. A four-key layout from `KeyboardLayouts.keyFeedbackPreview()` goes
through `KeyboardKeyGrid`; it discards editor actions. `KeyboardKey` owns all
keycap shapes, colors, labels, hints, icons and bounce motion. `KeyFeedbackState`
records press events, and `KeyFeedbackOverlay` draws after all keycaps so expanding
ripples, glow and sparkles can spill across neighboring keys. The demo reserves
space around the grid for that overflow. None of these effects change hit regions.

Press events survive even when down and up arrive before a frame is drawn.
The feedback layer retains tap popups and highlights for at least 90 ms, then
uses the normal popup exit animation. Bursts are bounded to 24 concurrent presses
and stop animating when finished. The demo follows the Key preview toggle;
swipe trails remain independent.

Sound & vibration offers System, Mechanical, Soft, Typewriter, Bubble, Chime,
Arcade, and Fumo. The chosen sound and volume persist independently of the
sound-on-keypress toggle. Each sound has an explicit Preview button. Previews
work with keypress sound disabled, but both previews and typing respect silent
and vibrate modes. Playback uses the system sonification audio stream and up to
four simultaneous SoundPool voices. Bundled audio is preloaded; no network or
file decoding occurs on the typing path. Players release their resources with
the settings page or IME service.

## Bundled assets

- `app/src/main/res/raw/fumo.mp3`: original supplied Fumo sound. SHA-256:
  `8ab45d0c12baddc46f8de26dd1ceb96157d57547117742ab2a872f24ad2a527a`.
  No author or license information was supplied with the file.
- `app/src/main/res/raw/key_*.wav`: original synthesized sounds generated for
  this project by `../utils/generate_key_sounds.py`. Run
  `python3 utils/generate_key_sounds.py` from the repository root to regenerate.
  Mono, 44.1 kHz, 16-bit PCM, with short edge fades and amplitude headroom.
- System uses Android's built-in key click and has no bundled asset.
