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

/** Opt-in physical GPU test; requires installed language models and public speech fixtures. */
class SpeechGpuLanguageTest {
    @Test fun japaneseAndChineseGpuMatchCpu() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        speechEngine(File(context.noBackupFilesDir, "speech-models").absolutePath).use { engine ->
            Log.i("FumoSpeechTest", "Required Vulkan adapter: ${engine.vulkanDevice()}")
            for ((model, language, file) in listOf(
                Triple(ModelId.JAPANESE_SMALL, Language.JAPANESE, "speech-reference-ja.wav"),
                Triple(ModelId.CHINESE_TINY, Language.CHINESE, "speech-reference-zh.wav"),
            )) {
                assertTrue("Install $model before this test", engine.models().single { it.id == model }.installed)
                val samples = speechTestAudio(context, file)
                Log.i("FumoSpeechTest", "$model starting CPU reference")
                val cpu = engine.transcribe(model, Backend.CPU, Precision.AUTO, language, samples)
                Log.i("FumoSpeechTest", "$model CPU text=${cpu.text}; starting Vulkan")
                val start = System.nanoTime()
                val gpu = engine.transcribe(model, Backend.VULKAN, Precision.AUTO, language, samples)
                Log.i("FumoSpeechTest", "$model backend=${gpu.backend}; text=${gpu.text}; timeMs=${(System.nanoTime()-start)/1_000_000}")
                assertEquals(Backend.VULKAN, gpu.backend)
                assertTrue(cpu.text.isNotBlank())
                assertEquals("$model GPU must match CPU", cpu.text, gpu.text)
            }
        }
    }
}
