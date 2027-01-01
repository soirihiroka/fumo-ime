package org.furrysoftwarefoundation.fumokeyboard

import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_bindings.speechEngine
import uniffi.ime_core.Language
import uniffi.ime_speech.Precision
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import java.io.File

/** Opt-in Qualcomm hardware proof; fixtures and selected model must already be installed. */
class SpeechHexagonTest {
    @Test fun quantizedEncoderContributesToTranscription() {
        val args = InstrumentationRegistry.getArguments()
        val model = ModelId.valueOf(args.getString("speechModel", "ENGLISH_TINY"))
        val language = when (model) {
            ModelId.JAPANESE_TINY, ModelId.JAPANESE_SMALL -> Language.JAPANESE
            ModelId.CHINESE_TINY -> Language.CHINESE
            else -> Language.LATIN
        }
        val fixture = when (language) {
            Language.JAPANESE -> "speech-reference-ja.wav"
            Language.CHINESE -> "speech-reference-zh.wav"
            else -> "speech-reference.wav"
        }
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val samples = speechTestAudio(context, fixture)
        speechEngine(File(context.noBackupFilesDir, "speech-models").absolutePath).use { engine ->
            Log.i("FumoSpeechTest", "Required Hexagon device: ${engine.hexagonDevice()}")
            assertTrue(engine.models().single { it.id == model }.installed)
            var started = System.nanoTime()
            val cpu = engine.transcribe(model, Backend.CPU, Precision.AUTO, language, samples)
            Log.i("FumoSpeechTest", "$model CPU text=${cpu.text}; timeMs=${(System.nanoTime()-started)/1_000_000}")
            var previousUsed = 0uL
            for (pass in 1..2) {
                started = System.nanoTime()
                val actual = engine.transcribe(model, if (pass == 1) Backend.HEXAGON else Backend.AUTO,
                    if (pass == 1) Precision.AUTO else Precision.INT8, language, samples)
                val stats = engine.hexagonStats()
                Log.i("FumoSpeechTest", "$model Hexagon pass=$pass text=${actual.text}; timeMs=${(System.nanoTime()-started)/1_000_000}; stats=$stats")
                assertEquals(Backend.HEXAGON, actual.backend)
                assertEquals(Precision.INT8, actual.precision)
                assertTrue("NPU output must contribute", stats.used > previousUsed)
                previousUsed = stats.used
                assertTrue(cpu.text.isNotBlank())
                assertEquals("$model reference transcript", cpu.text, actual.text)
            }
        }
    }
}
