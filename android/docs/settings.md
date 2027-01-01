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
- Typing & suggestions: correction, suggestions, personalization, contacts, and
  Backspace left swipe. Choose Characters (default) or Words; swipe left from
  Backspace to select text, then release to delete. Sliding back retracts the
  selection; returning to Backspace cancels. Characters keeps combining accents
  and emoji sequences together.
- Appearance: theme, key effects with tappable previews, swipe trails, height,
  landscape split, and key preview.
- Sound & vibration: eight key sounds with previews, volume, and vibration.
  See [key sounds and effects](key-sounds.md) for asset provenance and playback.
- Stickers: sticker library.
- Testing & debugging: a typing field with plain text, multiline, email, URL,
  phone, number, decimal, password, and numeric password modes; configurable
  IME actions; and hit-test visualization. Test text is kept only in memory.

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
long-press zero for plus (star also offers pause/wait). Password fields temporarily
use English letters and symbols without changing the selected language; numeric
passwords retain the numeric keypad. Passwords do not request automatic capitals.
