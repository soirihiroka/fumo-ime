# Settings icon sources

These are the 14 Rounded icon implementations used by the Android settings pages,
plus the unchanged MaterialSymbols namespace marker, from Composable Horizons
Compose Icons 2.2.1. Every Kotlin file is byte-identical to the official published
source artifact: no viewport, path, color, mirroring, geometry or API changes.
The original package/API is retained, so application icon call sites are unchanged.
Unused icon families and the thousands of unused Rounded implementations are not
compiled or packaged. The Rust keyboard's existing Skia icon assets are separate
and unchanged.

Upstream: https://github.com/composablehorizons/compose-icons/tree/81bcbb50a91ce57888c781e19e81207643df39fa

`sources.json` records source artifact URLs, exact hashes, selected archive members
and per-file hashes. The wrapper's pinned MIT license is packaged as
`ime-engine/licenses/Settings-Material-Symbols-Compose-MIT.txt`. Google's underlying
Material Symbols Apache 2.0 license is already packaged as
`ime-engine/licenses/Renderer-Material-Icons-Apache-2.0.txt`.

Run `python3 -m unittest discover -s utils -p test_settings_icon_sources.py` to
verify source bytes, license bytes and the exact set of settings icon references.
