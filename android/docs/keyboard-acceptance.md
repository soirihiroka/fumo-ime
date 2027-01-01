# Keyboard compatibility checks

Compare the same editor, language, layout, orientation, font size and input
flags on Gboard and FUMO. Use synthetic text in the test APK's
`PerfEditorActivity`. Set `IME_FLAG_NO_PERSONALIZED_LEARNING` for manual
reference runs and disable autofill. Never use a real conversation, a personal
document, clipboard history or contacts as test data. Keep recordings, raw
outputs, reference versions and device details in ignored build storage.

For release testing, use the approved physical device and the isolated
non-debuggable `releaseCheck` APK. Verify its package ID and the test target
before installation. Capture and restore the active IME, subtype, enabled
methods, display settings and test preferences. Use a separate empty
language store for first-install tests. Leave the user's main app intact.

## English and Latin

- Run `LanguageDataInstrumentedTest.shippedPacksInstallWithExactBytesInAnEmptyStore`.
  Verify the English dictionary and key model load offline on an empty store
  and that an upgrade preserves saved words and shortcuts.
- With US QWERTY and `TYPE_TEXT_FLAG_AUTO_CORRECT`, tap the actual keys for
  `Grok`, Space, `recieve`, Space. Expect `Grok receive `. Undo, press Space
  and check that the literal spelling remains. Type `teh` and Space and check
  for `the `. Check that `Elon` survives Space and that `lgbtq` offers
  `LGBTQ`. Run `englishAutocorrectPreservesNamesAndHonorsUndo` and
  `undoButtonRestoresOriginalWithoutNextWordSuggestions`. Repeat with the
  cursor moved before Undo and with an intervening editor change.
- Run `englishCorrectsSkippedAndRepeatedTapsWithoutChangingValidDoubles`.
  Check `wnts`, `keybooard` and `keyboarrd` through Space, Delete and Space
  again. Undo should keep the original spelling on the second Space.
  Confirm `letter` stays intact.
- Compare the first three words after `thank ` and `thank you `. Select one
  and verify a single insertion with correct spacing. Run
  `strongestNextWordIsCenteredAndSelectable` and compare `how are ` on both
  keyboards. Verify the center choice inserts `you`. In a fresh editor,
  repeat with `let me `, `talk to ` and `on my `. Check for `know`, `you`
  and `phone` in FUMO, and record each Gboard result independently.
  Check the first and second choices still use their original IDs, including
  after scrolling and expanding the list. With next-word suggestions
  disabled, check that ordinary completions still work. Run
  `englishContextAndTypingControlsAreIndependent`. Measure top-one and
  top-three accuracy on the [held-out split](../../ime-engine/data/latin/README.md#english-continuation-counts)
  separately from a same-editor comparison against Gboard.
- Run `englishContextSupportsContractionsAndEmojiAfterSpace`. Check that
  `I cant` corrects on Space and can be undone, that a saved spelling wins,
  and that choosing an emoji after Space preserves the preceding word.
- Run `englishAutocorrectRestoresMissingSpacesAndPreservesCompounds`.
  For a reference comparison, start each case in an empty text editor with
  autocorrection on and personalized learning disabled. Tap `withthe`,
  `inthe`, `thankyou`, `areyou`, `ofthe`, `forexample`, `forthe`, `howare`,
  `everyday` and `without`, each followed by Space. Check that the first eight
  gain a space and the last two stay intact. Undo a two-word replacement
  after existing text and verify the next Space accepts the literal.
- Run `englishRestoresJoinedPhrasesAndContractions` with lowercase suggestions
  off. Compare `ilove`, `iwant`, `iam`, `idont`, `icant`, `imgoing`, `iamgoing`,
  `iloveyou`, `howareyou` and `thisisthe` in a fresh editor. Check the strip
  before Space and the editor after Space. Delete should undo the whole
  replacement for `idontknow`. With autocorrection off, keep `imgoing` intact.
- Run `englishCaseSuggestionsPreserveLiteralAndRespectTypingSettings` and
  `englishContextCapitalizesNamesWithoutRewritingExistingText`. Compare the
  literal, the highlighted candidate and the actual result on Space. Include
  `i`, `monday`, `english`, `youtube`, `iphone`, `apple`, `march`, `nasa`,
  `chatgpt` and `openai`. Select a mixed-case suggestion, undo a capitalization
  and repeat with automatic capitalization and lowercase suggestions toggled
  independently. Compare typing `the united states`, `newyork` and `new york`
  separately. Check that text already in the editor stays intact. Compare
  `togo` alone, `want togo`, `want Togo` and `will bethe`. Undo the split.
  Check that the pending correction is bold and has an accessibility state
  description. Its brief reveal should leave touch targets stationary and
  respect the system animation scale.
- Test capitalization, contractions, curly apostrophes, modern terminology,
  misspellings, borrowed words, accented letters, regional spellings and
  mixed-case names with both taps and glide. Measure unintended replacements
  of valid words separately from successful typo corrections.
- Exercise every advertised subtype through Android's switcher and through
  FUMO's picker. Check punctuation, decimal and currency keys, long-press
  variants, switching back, and spellchecker language. Record differences
  between shared dictionary vocabulary and regional spelling conventions.

## Optional rows and emoji

- Run `latinStripBalancesWordsAndEmojiAndCommitsWholePhrases`. Compare the
  leading suggestions for `the`, `you`, `app`, `apple`, `pizza`, `dog` and
  `happy` before and after Space. Scroll to the broader prefix matches.
  Tap the ice cream emoji while typing `keep ice cream` and again in a new
  example after the trailing space. Check that only the first example
  replaces the two-word name. Delete once, checking the preceding text.
  Repeat with system animations disabled. Check that emoji motion leaves
  the actual touch and accessibility bounds stationary.
- In Appearance, check the number and password rows independently. Switch
  between the emoji and language keys, hide both, then hide comma and period.
  Verify that the spacebar grows and that period remains in email and URL
  editors. On QWERTY, AZERTY and QWERTZ, tap the first letter after resizing,
  slide from 1 to ½, and choose the same fraction through accessibility.
  Run `optionalRowsAndFooterRespectEditorModes` and
  `physicalTapsReachEveryAndroidEditorClassAndTextVariation`.
- Run `SettingsActivityNavigationTest.appearanceKeyOptionsPersistAndEmojiSizeCanBeReset`.
  Check the size slider, step buttons, sample row, persistence and reset. At
  75%, 100% and 135%, check visible columns against the actual touch targets.
- Run `quickEmojiRowCommitsAndSlidesToToneWithoutOpeningPicker`,
  `emojiPickerSearchCategoriesVariantsAndEmptyStates` and
  `emojiSlideToToneCommitsOnceAndDeletesAsOneGrapheme`. Try each combination
  of the two row switches. Check for a single commit on release, cancellation
  outside the popup, and a single deletion for a toned emoji. With synthetic
  recents, compare the order of entries and check private fields for leakage.
- In the emoji tray, scroll from Recents to Smileys. The single category
  button follows the visible section and the search field stays wide. Tap
  the button, jump to Animals, scroll within the section and tap the
  magnifier. The row folds back to the current icon without moving the grid
  or starting a query. Tap the field to search. Check the ABC return path.
  Repeat at a narrow width and with animations disabled. At normal speed,
  check the first frame after a pause and reverse the row while it opens.
  The highlight should stay legible and moving tabs should ignore touches.
- Run `emojiSearchScrollsBothRowsAndKeepsSuggestionsPrivate` in portrait
  with the standard English layout and default emoji size. Search for
  `heart`, scroll the two-row grid, delete the final letter and tap the
  suggested word. Confirm that the search text and results update while
  the keys and host document stay in place. Check `hearts` and select ❤️.
  Compare the opening transition and result updates at normal speed and
  with animations disabled. In landscape, check the compact row.
- Run `emojiQueriesAndSwipeDeletionNeverEditHostAcrossScripts` and
  `nativeHebrewArabicAndHindiUseRealKeysAndKeepEmojiQueriesPrivate`.
  Check that conversions stay available during Japanese input and local
  query edits leave the host text intact.
- Run `kaomojiTabScrollsCommitsAndReturnsToEmoji`. Select the `:-)` tab.
  Insert a classic face, delete one character and insert a heart and a shrug.
  Check the exact editor contents including the backslash. Swipe the category
  strip and confirm that text insertion preserves the selected category. Drag
  the first grid row offscreen and back without lifting. The row should return
  without inserting another face. Check the return paths to emoji and ABC.
- Record transitions between letters, symbols, the picker and search. Check
  that the keyboard stays anchored and the drawing buffer stays the same
  size through the animation. Repeat in landscape, with animations off and
  with the largest supported font size.

## Switching languages

Run the first-use case separately from installed-pack checks. Switch to an
uninstalled language, start typing during download, then verify that the
composition survives installation and that a new word uses the installed
decoder. Record the time to first usable candidates.

For installed-pack checks, run
`LanguageDataInstrumentedTest.prepareSelectedNativeKeyboardFixtures` with
`installKeyboardLanguageFixtures=true` and
`languagePackLocales=en_US,ja_JP,zh_CN,es_ES`. Then run
`nativeCandidatesPickerAndCjkModes` and
`japaneseQwertyKeepsTheSameLatinGlyphPixelsAsEnglish`. Include the first word
after switching and the first word after restarting the IME.

## Speech cache and CPU fallback

Run `cargo test --locked -p ime-qnn-cache` in `ime-engine/`. From the repository
root run `python3 -m unittest discover -s utils -p test_qnn_context_cache.py`
to exercise the native session wrapper across processes. The tests check v1
compatibility, concurrent readers, interrupted writes, corruption and eviction.

For the opt-in SDM845 fallback check, put the eight original English Tiny files
listed in `ime-engine/crates/ime-speech/src/models/onnx.rs` in
`android/app/build/speech-fixture/english-tiny/`. Verify sizes and SHA-256
against that list. Add `speech-reference.wav` in the same directory with about
ten seconds of synthetic English speech in 16 kHz mono signed 16-bit PCM.
Build `:app:assembleReleaseCheck` and `:app:assembleReleaseCheckAndroidTest`
with `-PfumoReleaseCheck=true -PfumoSpeechFixture=true`. Verify the fixture
appears only in the instrumentation APK. Follow the device precautions above.

Run `SpeechQnnUnsupportedHardwareWorkerTest.unsupportedHtpKeepsProgressiveOriginalCpuRecognition`
with instrumentation arguments `-e expectQnnCpuFallback true -e useSpeechFixture true`.
Check for progressive text and identical CPU and fallback words in separate
workers, an actual provider failure, and zero consumed HTP results. A skip does
not count as a pass. The test removes the files it staged and its UUID cache.
Rebuild and replace the QA instrumentation APK without `-PfumoSpeechFixture`
afterwards. Successful HTP execution requires a separate supported device test.

## Additional comparisons required before claiming full parity

| Area | Checks |
| --- | --- |
| Languages and input modes | Enumerate installable languages, layouts and offline behavior. Test mixed-language prediction, Japanese QWERTY conversion, Simplified Pinyin, handwriting and stylus input. |
| Editing | Check selections, cursor glide, deletion gestures, undo, double-space timing, swipe trails, recorrection and editor-provided completions. |
| Corrections | Compare spellcheck underlining, grammar suggestions, offensive-word filtering, contact suggestions, personal dictionaries and opt-outs across editor types. |
| Layout and tools | Check number and password rows, alternate punctuation, emoji and language keys, resizing, one-handed and split modes, themes, toolbar customization, translation and voice input. |
| Emoji and media | Compare suggestions, quick access and recent rows, grid sizing, search, tone selection, flags and joined sequences, stickers, GIFs, kaomoji and emoji combinations. Check single-grapheme deletion and cancellation. |
| Clipboard | Use synthetic fixtures for text, images, extracted fields, pinned items and screenshot suggestions. Verify private fields suppress history and learning. |
| Accessibility | Check spoken labels and actions, focus order, RTL, large fonts, color contrast, touch targets, hardware navigation and disabled system animations. |
| Motion and performance | Record open, close, scroll, category jumps, long-press, undo, drag cancellation and interrupted transitions. Check frames for blank surfaces, stale targets, resizing and jumps. Compare cold and warm startup, tap latency, dropped frames, memory and battery under the same workload. |

An option in a menu alone does not establish equivalent behavior. Keep
unavailable features, failed checks and untested cases separate in each run.
