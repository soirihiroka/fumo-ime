# UI localization

The UI follows Android's system language, or the app language selected in Android
Settings. **Languages & input → App language** opens that system picker. Typing
languages, saved keyboard IDs, layouts and dictionaries are independent of it.
Unsupported UI locales fall back to English.

The 25 typing languages have UI catalogs, with additional Brazilian Portuguese
and Simplified/Traditional Chinese variants. Spanish covers Spain and Mexico;
Traditional Chinese covers Taiwan and Hong Kong. Language and layout names remain
in their native writing systems so users can recognize their keyboards.

- `app/src/main/res/values*/ui_strings.xml`: settings, setup, permissions,
  dictionary, speech, notifications, and image-library messages.
- `ime-bridge/src/main/res/values*/ui_strings.xml`: native keyboard controls and
  accessibility labels. `NativeStrings.kt` resolves Android resources and plurals
  before passing them to Rust's `SurfaceStyle`. Rendered UI and accessibility use
  the same text. Android resolves strings only when locale or sticker count changes.
- `app/src/main/res/xml/locales_config.xml`: languages offered by Android's picker.

Use named string resources and positional format arguments instead of assembling
sentences in Kotlin or Rust. Counts use Android plurals, and percentages use the
app locale. Keep stable preference, protocol and keyboard identifiers untranslated.
Product/model names, original license text, upstream emoji names and diagnostic
messages from native libraries retain their original text.

Translations were initially machine translated using Google Translate in November
2026, with spot corrections to common controls. They have not received a full
native-speaker review. The XML files are the editable, shipped source; translation
requires no service, API key, dependency, or network request at runtime. Review
terminology and long labels with native speakers before declaring translations
linguistically verified.

Run the catalog checks with:

```sh
python3 -m unittest discover -s utils -p 'test_localization.py'
```

`LocalizationInstrumentedTest` exercises Android locale fallback, script/region
selection, plural rules and formatted resources on a device without changing its
language. Rust's renderer tests verify localized control semantics while keeping
input characters and editor-provided action labels intact.
