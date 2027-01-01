# Native reactive UI

`Scene` owns keyboard and panel state, contacts, prediction-sheet drag progress,
scrolling, springs, and modal navigation. Android delivers surfaces, raw pointer
samples, editor operations, and accessibility requests. Layout and artwork stay
in Rust; there is no Kotlin geometry or pixel bridge.

Adaptive letter hit areas use the shared next-key model after every decoder
update. With glide enabled, ordinary taps use the same native contact transport
as swipes: prediction context comes from the decoder's resolved input spelling,
including pending romaji and the actual caret, rather than counting contact
frames as keystrokes. Replayed or canceled frames therefore cannot duplicate
context. Hit edges freeze while contacts are held, apply queued priors on lift,
and retain the current priors across layout/size rebuilds. Keycap artwork and
popup anchors keep their base layout geometry. Borders only redistribute the
padding between neighboring painted caps; every visible key keeps all its taps.
The native painter supplies the actual compact/tablet/specialized cap inset to
interaction. The hit-border overlay paints
the same adaptive geometry used by the next touch.

The rendering path is:

1. State changes invalidate the derived revision. Keyboard layouts and panel
   flows resolve with Taffy; unchanged flow inputs reuse cached geometry.
2. Painting registers an immutable `ControlFrame` from those same layout boxes
   and visual masks. A pill supplies its painted rounded rectangle; the microphone
   supplies its painted circle. A larger touch target is explicit `hit_shape`,
   separate from the ink mask. No command-to-corner-radius inference exists.
3. Hit testing, accessibility bounds, and GPU ripple drawing consume that frame.
   `ControlId` identifies a widget or a keyed item independently of its index.
   Candidate strip and sheet instances use separate roles; clipboard identity
   uses the entry ID, rather than clipboard contents.
4. Clips remain fixed in logical viewport coordinates. Control transforms move
   with scrolling or predictive Back. Ripple hotspots stay normalized within the
   control, so released ink follows the current item geometry. Removed controls
   cannot leave stale ink and cancel their captured press.

The derived control revision includes scene and semantics epochs, prediction
progress, predictive Back progress, both scroll offsets, and document revision.
Unchanged revisions return the same `Arc<ControlFrame>` and make registration
and stack operations no-ops. Ink-only frames therefore do not rebuild control
maps or masks. A new immutable frame has a distinct version; accessibility reads
its nodes, native height, and version together under the Scene lock.

Prediction expansion is direct manipulation while a pointer owns its handle:
absolute finger displacement sets the continuous progress and clip height on
each move. Release selects a velocity/position target for the native spring;
CANCEL returns to the pre-drag state. The expand handle keeps its identity when
its displayed action changes to collapse. Native panel scrolling uses AOSP's
OverScroller spline, independently of the prediction spring.

`ripple.rs` and `android/draw/ripples.rs` use the vendored AOSP patterned shader
and a Rust animation session. The visual control mask and clip chain are applied before
shader drawing. Key effects use the actual painted keycap mask through the shared
native keycap helper. Source receipts and the exact shader verifier are under
`assets/aosp-ripple` and `utils/verify_aosp_ripple.py`. Only the verifier
fetches the three pinned AOSP Java references. It checks their hashes on
each run and caches them in `ime-engine/target/aosp-ripple`. The Android
build uses the checked-in SkSL and Rust sources and works offline.

Portable tests cover exact rounded hits, clipped scrolling geometry, stable
identities, disappearing controls, unchanged-frame reuse, continuous drag,
release/cancellation, modal navigation, and token ownership. Android GPU shader
compilation and live pixel/gesture checks are separate validation steps; a host
unit-test pass alone cannot prove rendered correctness or frame timing.

The emoji picker is a native controller retained independently of the EGL surface.
It owns category selection, catalog results, a private query decoder and a native
query document. Query keys, conversion, cursor movement, clearing and Back never
pass through the Android host editor. Only a selected emoji creates an ordinary
host edit token; recents remain in the existing Rust engine store. Android supplies
panel navigation and localized strings, with no emoji result/state DTOs.

The quick row and the picker share Unicode metadata, variant selection and
insertion. Search replaces the optional quick row. On tall portrait screens
`SearchGrid` lays out two rows of emoji in columns above the query. The
`PanelHorizontal` layer scrolls the result grid while the candidate layer
scrolls the query decoder’s words and conversions below it. Short screens
retain one row shared between results and conversions. The backing surface
reserves enough space for search without expanding the browse tray.
Android measures the visible keyboard for editor insets and bottom-aligns the
larger backing surface. This keeps the keys anchored while the toolbar moves
and avoids replacing the surface during the transition.

The text-face tab uses the same grid, scroll positions and category animation
as Unicode emoji. Its sections come from `ime-emoji/src/expressions/faces.rs`.
It groups the existing packed entries by mood and supplements them with
project-authored text faces. Selection validates the entire string before
committing it after any composition. It never writes to Unicode emoji history.
A drag that crosses the movement threshold belongs to the viewport so it
continues after the originating item is culled.

Control registration is one-to-one between semantic node and stable identity.
Replacing a provisional registration removes its old hit mask and order entry;
reordering a stable identity removes its old semantic alias. Frames are accepted
only when their content, geometry, scroll and document revisions still match.
Panel transitions retire obsolete controls immediately. A stale painted snapshot
is discarded together with its controls and redrawn, rather than publishing pixels
from one revision alongside hit/accessibility state from another.
