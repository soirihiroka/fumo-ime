package org.furrysoftwarefoundation.fumokeyboard

import android.content.Context
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.Locale
import java.util.UUID
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustIme
import org.furrysoftwarefoundation.fumokeyboard.core.EditorOperation
import org.furrysoftwarefoundation.fumokeyboard.core.EditorSession
import org.furrysoftwarefoundation.fumokeyboard.core.EngineUpdate
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.core.KeyAction
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.ime_bindings.EngineException
import uniffi.ime_bindings.InputEngine
import uniffi.ime_bindings.defaultSettings
import uniffi.ime_core.Action
import uniffi.ime_core.EditorKind
import uniffi.ime_core.JapaneseMode
import uniffi.ime_core.Language
import uniffi.ime_core.Operation
import uniffi.ime_core.Session
import uniffi.ime_core.Update
import uniffi.ime_engine.Request
import uniffi.ime_engine.Response

/**
 * Real Android adapter and generated Rust bindings, with no UI/settings changes.
 * Native-only kana actions use InputEngine; RustIme intentionally exposes only
 * editor effects and leaves the candidate list inside the native surface.
 */
@RunWith(AndroidJUnit4::class)
class OfflineLayoutsInstrumentedTest {
    private val context: Context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun isolated(block: (String, File) -> Unit) {
        val parent = context.createDeviceProtectedStorageContext().noBackupFilesDir.canonicalFile
        val namespace = "instrumentation-offline-layouts-${UUID.randomUUID()}"
        val storage = parent.resolve(namespace)
        try {
            block(namespace, storage)
        } finally {
            // Delete only this invocation's newly allocated namespace, after
            // every native owner has closed; never touch the app's rust-ime dir.
            check(storage.canonicalFile.parentFile == parent)
            check(storage.name.startsWith("instrumentation-offline-layouts-"))
            assertTrue("Could not remove isolated test storage $namespace", !storage.exists() || storage.deleteRecursively())
        }
    }

    private fun InputEngine.configureForTest() {
        request(Request.Configure(defaultSettings().copy(
            autoCorrection = false, personalizedSuggestions = false, candidateCount = 48uL,
            autoSpaceAfterCandidate = false,
        )))
    }

    private fun InputEngine.start(language: Language, tag: String, scheme: String, generation: Long = 271L) {
        request(Request.InputScheme(language, scheme))
        request(Request.Start(language, Session(
            generation, EditorKind.TEXT, true, false, Locale.forLanguageTag(tag), true, "", "", true, true,
        )))
    }

    private fun InputEngine.input(action: Action): Update =
        (request(Request.Input(action)) as Response.Update).v1

    private fun nativeCommitted(update: Update): String =
        update.operations.filterIsInstance<Operation.Commit>().joinToString("") { it.text }

    private fun editorCommitted(update: EngineUpdate): String =
        update.operations.filterIsInstance<EditorOperation.Commit>().joinToString("") { it.text }

    private fun editorSession(tag: String, scheme: String, generation: Long = 271L) =
        EditorSession(generation = generation, locale = tag, layout = scheme, privateMode = true)

    @Test fun nativeKanaCyclesConfirmFlickTextAndScriptModes() = isolated { _, storage ->
        InputEngine(storage.resolve("native").absolutePath).use { engine ->
            engine.configureForTest()
            engine.start(Language.JAPANESE, "ja-JP", "kana12")
            assertEquals("あ", engine.input(Action.KanaKey("あ")).composition.text)
            assertEquals("い", engine.input(Action.KanaKey("あ")).composition.text)
            assertEquals("あ", engine.input(Action.ReverseCycle).composition.text)
            val confirmed = engine.input(Action.MoveCursor(0))
            assertEquals("あ", confirmed.composition.text)
            assertFalse(confirmed.operations.any { it is Operation.MoveCursor })
            assertEquals("ああ", engine.input(Action.KanaKey("あ")).composition.text)
            // A selected flick is exact text, so repeated selections append.
            engine.input(Action.Text("き", -1, -1))
            assertEquals("ああきき", engine.input(Action.Text("き", -1, -1)).composition.text)
            assertEquals("ああきき", nativeCommitted(engine.input(Action.Enter)))

            engine.start(Language.JAPANESE, "ja-JP", "kana12", 272L)
            engine.input(Action.Text("は", -1, -1))
            assertEquals("ば", engine.input(Action.ToggleKana).composition.text)
            assertEquals("ぱ", engine.input(Action.ToggleKana).composition.text)
            engine.input(Action.Text("つ", -1, -1))
            assertEquals("ぱっ", engine.input(Action.ToggleKana).composition.text)
            engine.input(Action.Cancel)
            engine.input(Action.SetJapaneseMode(JapaneseMode.KATAKANA))
            assertEquals("ガッコウ", engine.input(Action.Text("がっこう", -1, -1)).composition.text)
            engine.input(Action.SetJapaneseMode(JapaneseMode.HALF_KATAKANA))
            assertEquals("ﾊﾟ", engine.input(Action.Text("ぱ", -1, -1)).composition.text)
        }
    }

    @Test fun androidJapaneseProfilesConvertAndPreserveGodanAndJisInput() = isolated { namespace, _ ->
        RustIme(context, namespace, useSystemVocabulary = false).use { ime ->
            ime.configure(suggestions = true, personalizedSuggestions = false, autoCorrection = false)
            val japanese = ime.engine(InputLanguage.JAPANESE)
            japanese.start(editorSession("ja-JP", "gojuon"))
            japanese.process(KeyAction.Text("あ"))
            assertEquals("五十音 is direct kana, not a cycling keypad", "ああ", japanese.process(KeyAction.Text("あ")).composition.text)
            japanese.start(editorSession("ja-JP", "gojuon", 270L))
            for (kana in listOf("に", "ほ", "ん")) japanese.process(KeyAction.Text(kana))
            assertEquals("日本", japanese.process(KeyAction.Convert).composition.text)
            assertEquals("日本", editorCommitted(japanese.process(KeyAction.Enter)))

            japanese.start(editorSession("ja-JP", "godan", 272L))
            japanese.process(KeyAction.Text("k"))
            assertEquals("かん", japanese.process(KeyAction.Text("<")).composition.text)
            assertEquals("かん", editorCommitted(japanese.process(KeyAction.Enter)))
            japanese.start(editorSession("ja-JP", "godan", 273L))
            japanese.process(KeyAction.Text("k"))
            assertEquals("きゃ", japanese.process(KeyAction.Text("#")).composition.text)

            // Saved settings use kana_jis, so also exercise that public alias.
            japanese.start(editorSession("ja-JP", "kana_jis", 274L))
            japanese.process(KeyAction.Text("は"))
            assertEquals("ば", japanese.process(KeyAction.Text("゛")).composition.text)
            val voiced = japanese.process(KeyAction.Text("ｳﾞ"))
            assertEquals("ばゔ", voiced.composition.text)
            assertEquals("Android cursor offsets are UTF-16", voiced.composition.text.length, voiced.composition.cursor)
        }
    }

    @Test fun chineseProfilesReachTheirRealOfflineConversionsAndEditorEffects() = isolated { namespace, storage ->
        RustIme(context, "$namespace/adapter", useSystemVocabulary = false).use { ime ->
            ime.configure(suggestions = true, personalizedSuggestions = false, autoCorrection = false)
            InputEngine(storage.resolve("native").absolutePath).use { engine ->
                engine.configureForTest()
                val chinese = ime.engine(InputLanguage.CHINESE)
                for ((index, sample) in listOf(
                    ChineseSample("qwerty", "zh-CN", "nihao", "你好"),
                    ChineseSample("pinyin9", "zh-CN", "64426", "你好"),
                    ChineseSample("zhuyin", "zh-TW", "ㄋㄧˇㄏㄠˇ", "你好"),
                    ChineseSample("zhuyin9", "zh-TW", "2739", "你好"),
                    ChineseSample("shuangpin", "zh-CN", "nihc", "你好"),
                    ChineseSample("stroke", "zh-CN", "3235234", "你"),
                    ChineseSample("cangjie", "zh-TW", "onf", "你"),
                    ChineseSample("quick", "zh-TW", "of", "你"),
                    ChineseSample("wubi", "zh-CN", "wqiy", "你"),
                ).withIndex()) {
                    val generation = 300L + index
                    engine.start(Language.CHINESE, sample.locale, sample.scheme, generation)
                    val update = engine.input(Action.Text(sample.code, -1, -1))
                    val candidate = update.candidates.find { it.text == sample.expected }
                    assertNotNull("${sample.scheme}/${sample.code}: ${update.candidates}", candidate)
                    val committed = engine.input(Action.SelectCandidate(requireNotNull(candidate).id))
                    assertEquals(generation, committed.generation)
                    assertEquals(sample.expected, nativeCommitted(committed))
                    assertTrue(committed.composition.text.isEmpty())

                    // The production Android adapter must preserve the selected
                    // input scheme and map Unicode editor offsets correctly.
                    chinese.start(editorSession(sample.locale, sample.scheme, generation))
                    val composing = chinese.process(KeyAction.Text(sample.code))
                    assertEquals(sample.scheme, sample.code, composing.composition.text)
                    assertEquals(sample.code.length, composing.composition.cursor)
                    assertEquals(sample.code.dropLast(1), chinese.process(KeyAction.Delete).composition.text)
                    chinese.process(KeyAction.Cancel)
                    Log.i("FumoOfflineLayouts", "${sample.locale}/${sample.scheme}: ${sample.code} -> ${sample.expected}")
                }
            }
        }
    }

    @Test fun q9RequiresExplicitImportAndPersistsOnlyItsOwnValidatedTable() = isolated { namespace, storage ->
        // Synthetic user-table codes test import semantics; they are not claimed
        // to be vendor Q9 encodings or a bundled proprietary Q9 dictionary.
        val table = "# instrumentation user table\n123\t你好\t100\n124\t世界\t90\n"
        RustIme(context, namespace, useSystemVocabulary = false).use { ime ->
            val chinese = ime.engine(InputLanguage.CHINESE)
            val missing = runCatching { chinese.start(editorSession("zh-TW", "q9")) }.exceptionOrNull()
            assertTrue("Q9 must not silently use another dictionary: $missing", missing is EngineException.Engine)
            assertTrue(runCatching { ime.importChineseCodeTable("q9", "0\tbad") }.isFailure)
            assertEquals(2uL, ime.importChineseCodeTable("q9", table))
            chinese.start(editorSession("zh-TW", "q9", 401L))
            chinese.process(KeyAction.Text("123"))
            assertEquals("你好", editorCommitted(chinese.process(KeyAction.Convert)))
            assertTrue(runCatching { ime.importChineseCodeTable("q9", "123\tbad\tNaN") }.isFailure)
        }
        // Reopen the exact isolated storage via the generated API to verify the
        // imported mapping survives handle destruction and failed replacement.
        InputEngine(storage.absolutePath).use { engine ->
            engine.configureForTest()
            engine.start(Language.CHINESE, "zh-TW", "q9", 402L)
            val update = engine.input(Action.Text("124", -1, -1))
            val candidate = update.candidates.find { it.text == "世界" }
            assertNotNull(update.candidates.toString(), candidate)
            assertEquals("世界", nativeCommitted(engine.input(Action.SelectCandidate(requireNotNull(candidate).id))))
        }
    }

    @Test fun representativeExpandedLatinModelsCompleteCorrectAndKeepAccentedText() = isolated { namespace, storage ->
        RustIme(context, "$namespace/adapter", useSystemVocabulary = false).use { ime ->
            ime.configure(suggestions = true, personalizedSuggestions = false, autoCorrection = false)
            InputEngine(storage.resolve("native").absolutePath).use { engine ->
                engine.configureForTest()
                val latin = ime.engine(InputLanguage.LATIN)
                // Deliberately representative: exhaustive all-locale/model-data
                // coverage is in Rust, without a long Android cold-load sweep.
                for ((index, sample) in listOf(
                    LatinSample("es-ES", "niño", "niñ", "niñp", "información"),
                    LatinSample("el-GR", "καλημέρα", "καλημέρ", "καλημέρσ", "κόσμος"),
                    LatinSample("pl-PL", "dziękuję", "dziękuj", "dziękujx", "dziękuję"),
                    LatinSample("sv-SE", "tack", "tac", "tacx", "smörgås"),
                    LatinSample("tr-TR", "merhaba", "merhab", "merhabx", "ışık"),
                    LatinSample("nl-NL", "bedankt", "bedank", "bedanlt", "ideeën"),
                ).withIndex()) {
                    val generation = 500L + index
                    engine.start(Language.LATIN, sample.locale, "qwerty", generation)
                    val update = engine.input(Action.Text(sample.prefix, -1, -1))
                    val candidate = update.candidates.find { it.text == sample.word }
                    assertNotNull("${sample.locale}: missing ${sample.word}: ${update.candidates}", candidate)
                    assertEquals(sample.word, nativeCommitted(engine.input(Action.SelectCandidate(requireNotNull(candidate).id))))
                    val correction = (engine.request(Request.Spellcheck(Locale.forLanguageTag(sample.locale), sample.typo, 16uL)) as Response.Spellcheck).v1
                    assertFalse("${sample.locale}: typo unexpectedly valid", correction.valid)
                    assertTrue("${sample.locale}: ${correction.suggestions}", correction.suggestions.contains(sample.word))

                    latin.start(editorSession(sample.locale, "qwerty", generation))
                    val composing = latin.process(KeyAction.Text(sample.accented))
                    assertEquals(sample.accented, composing.composition.text)
                    assertEquals(sample.accented.length, composing.composition.cursor)
                    assertEquals(sample.accented, editorCommitted(latin.process(KeyAction.Enter)))
                    Log.i("FumoOfflineLayouts", "${sample.locale}: completion/correction/accented editor text verified")
                }
            }
        }
    }

    private data class ChineseSample(val scheme: String, val locale: String, val code: String, val expected: String)
    private data class LatinSample(val locale: String, val word: String, val prefix: String, val typo: String, val accented: String)
}
