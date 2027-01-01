package org.furrysoftwarefoundation.fumokeyboard

import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.Locale
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.ime_bindings.EngineException
import uniffi.ime_bindings.InputEngine
import uniffi.ime_bindings.defaultSettings
import uniffi.ime_core.*
import uniffi.ime_dictionary.UserWord
import uniffi.ime_engine.Request
import uniffi.ime_engine.Response
import uniffi.ime_key.*

/** Calls the generated Kotlin API on Android, including its native allocation/lifetime path. */
@RunWith(AndroidJUnit4::class)
class UniFfiInstrumentedTest {
    @Test fun runtimeTelemetryIsDisabledBeforeNativeInitialization() {
        val context = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
        assertTrue(context.applicationContext is FumoApplication)
        assertEquals("1", android.system.Os.getenv("ORT_DISABLE_TELEMETRY"))
        assertNull(context.packageManager.resolveContentProvider(
            context.packageName + ".onnxruntime_telemetry_initializer", 0))
    }

    @Test fun typedBindingsCarryUnicodeVocabularyErrorsAndPrivacy() {
        val engine = InputEngine(null)
        engine.use {
            assertEquals(Key.Kana(KanaKey.SMALL_TSU), keyFromCharacter('っ'.code.toUInt()))
            assertEquals(Key.Unicode(0x1f600u), keyFromCharacter(0x1f600u))
            assertEquals(Key.Latin(LatinKey.Q), keyFromCharacter('Q'.code.toUInt()))
            val locale = Locale.US
            val session = Session(41, EditorKind.TEXT, true, false, locale, false, "", "", true, true)
            engine.request(Request.Configure(defaultSettings().copy(autoCorrection = false)))
            engine.request(Request.ExternalVocabulary(Language.LATIN, locale,
                listOf(UserWord("😀日本", 250u, "ufx"))))
            engine.request(Request.Start(Language.LATIN, session))
            val update = (engine.request(Request.Input(Action.Text("ufx", -1, -1))) as Response.Update).v1
            assertEquals(41L, update.generation)
            val candidate = update.candidates.single { it.text == "😀日本" }
            val committed = (engine.request(Request.Input(Action.SelectCandidate(candidate.id))) as Response.Update).v1
            assertTrue(committed.operations.filterIsInstance<Operation.Commit>().any { it.text.contains("😀日本") })
            engine.request(Request.Start(Language.LATIN, session.copy(generation = 42, privateMode = true)))
            val privateUpdate = (engine.request(Request.Input(Action.Text("ufx", -1, -1))) as Response.Update).v1
            assertFalse(privateUpdate.candidates.any { it.text == "😀日本" })
            assertTrue((engine.request(Request.LatinWords(locale)) as Response.LatinWords).v1.isEmpty())
            val failure = runCatching { engine.request(Request.CjkWords(Language.LATIN, locale)) }.exceptionOrNull()
            assertTrue("Rust errors must arrive as generated exceptions: $failure", failure is EngineException.Engine)
            // An expected engine error must not invalidate the native object.
            assertTrue(engine.request(Request.Finish) is Response.Update)
        }
        engine.close() // Generated lifetime management is idempotent.
        assertTrue(runCatching { engine.request(Request.Finish) }.exceptionOrNull() is IllegalStateException)
    }
}
