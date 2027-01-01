# Settings navigation

The launcher opens a category page with connected, rounded cards. Subpages use
slide/fade transitions and return to their parent with toolbar or system Back.
Predictive back scrubs the same transition with the edge swipe: release commits
the return and cancellation restores the current page. The whole page, including
its app bar, participates; keyboard language/layout selection uses the same flow.

- Set up your keyboard: Android enable/select steps. The entry is present only
  while FUMO is disabled or not selected; completion returns to the main page
  and removes the entry.
- Languages & input: enabled keyboard layouts, personal dictionaries, and the
  speech model manager. Speech models remain global because voice typing uses
  the selected model independently of the active keyboard layout.
- Typing & suggestions controls auto-correction, capitalization, double-space
  periods, offensive-word filtering, personalization and contacts. With
  suggestions enabled, next-word predictions and automatic emoji suggestions
  can be toggled separately. Explicit emoji shortcodes remain available when
  automatic emoji suggestions are off. For Backspace, choose Characters
  (default) or Words. Swipe left to select text, then release to delete.
  Sliding back retracts the selection. Returning to Backspace cancels.
  Characters keeps combining accents and emoji sequences together.
- With auto-correction and capitalization on, a lowercase word can become
  a name or a day on Space. A second spelling such as `Apple` for `apple`
  can be selected directly. Turn off capitalization to keep those choices
  manual. Prefer lowercase suggestions hides automatic case alternatives.
  The literal candidate always keeps the capitalization you typed.
- Appearance controls the theme, key effects with tappable previews, swipe
  trails, height, landscape split, key previews, optional rows and emoji size.
  QWERTY, QWERTZ and AZERTY have independent number rows for normal typing
  (off by default) and passwords (on by default). Choose the emoji key
  (default), the language switch key, or turn both off. Tap the language key
  to cycle through enabled layouts or hold it to choose one. Hiding comma or
  period gives the spacebar more room. Email and URL layouts retain period.
  Enable the emoji row on letters, symbols or both. Both start off. Hold an
  emoji with a corner mark and slide to choose a skin tone. With personalization
  enabled, recent choices appear first in ordinary text fields. Private text
  fields use a fixed selection and passwords hide the row. The size control
  adjusts the picker and row together. Reset size restores 100%.
- Sound & vibration: eight key sounds with previews, volume, and vibration.
  See [key sounds and effects](key-sounds.md) for asset provenance and playback.
- Stickers: sticker library.
- Testing & debugging: a typing field with plain text, multiline, email, URL,
  phone, number, decimal, password, and numeric password modes; configurable
  IME actions; and hit-test visualization. Test text is kept only in memory.

In the emoji picker, tap the category icon beside the search field to show
all categories. The magnifier folds the row away. Tap the field to search.
On tall screens, swipe horizontally through both rows of results. Tapping
a word below the field updates the search. Only the emoji you select goes
into the app. Hold a marked result for tone choices.

The `:-)` tab in the emoji picker opens text faces. Drag the category strip to
find a group, tap its name to jump to it, or scroll the full grid. A face is
inserted as literal text. Backspace removes one character at a time. Use the
smiley tab to return to emoji or ABC to return to typing.

Personal dictionaries are selected by language, independently of layout and
whether the keyboard is currently enabled. English supports optional shortcuts;
Japanese uses kana readings; Chinese uses Pinyin readings. All three support
adding/deleting words and clearing learned history while retaining explicit
entries. The common editor routes to the existing Rust dictionary APIs; it does
not duplicate dictionaries or migrate stored vocabulary.

`SettingsApp.kt` owns category navigation and preferences;
`KeyboardActivationScreen.kt` owns Android activation;
`KeyboardSettingsScreen.kt` owns language/layout editing;
`PersonalDictionaryEditor.kt` owns personal vocabulary editing.

Number fields use a four-column rounded keypad with comma/zero/decimal along the
bottom. Phone fields have dial-pad letter hints, dedicated star/hash keys, and
long-press zero for plus (star also offers pause/wait). Password fields keep the
Latin letter order for AZERTY and QWERTZ, with ASCII primary letters. Non-Latin
layouts temporarily use English keys without changing the selected language.
Numeric passwords retain the numeric keypad. Passwords do not request automatic
capitals.
