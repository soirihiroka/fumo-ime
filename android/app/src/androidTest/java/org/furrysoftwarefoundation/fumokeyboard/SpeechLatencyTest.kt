package org.furrysoftwarefoundation.fumokeyboard

import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_bindings.speechEngine
import uniffi.ime_core.Language
import uniffi.ime_speech.*
import java.io.File

/** Opt-in real PCM timing, including first-use verification/model load. */
class SpeechLatencyTest {
    @Test fun coldWarmAndStreamingLatency() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val args = InstrumentationRegistry.getArguments()
        val backend = Backend.valueOf(args.getString("speechBackend", "CPU").uppercase())
        val model = ModelId.valueOf(args.getString("speechModel", "ENGLISH_TINY"))
        val language = when (model) {
            ModelId.JAPANESE_TINY, ModelId.JAPANESE_SMALL -> Language.JAPANESE
            ModelId.CHINESE_TINY -> Language.CHINESE
            else -> Language.LATIN
        }
        val samples = speechTestAudio(context)
        speechEngine(File(context.noBackupFilesDir, "speech-models").absolutePath).use { engine ->
            val results = mutableListOf<String>()
            repeat(3) { pass ->
                val start = System.nanoTime()
                val result = engine.transcribe(model, backend, Precision.AUTO, language, samples)
                val ms = (System.nanoTime() - start) / 1e6
                results += result.text
                assertTrue(result.text.isNotBlank())
                Log.i("FumoSpeechLatency", "model=$model requested=$backend actual=${result.backend} precision=${result.precision} pass=$pass audioMs=${samples.size/16} elapsedMs=$ms text=${result.text}")
            }
            assertEquals(results[0], results[1])
            assertEquals(results[1], results[2])
            engine.stream(model, language, backend, Precision.AUTO).use { stream ->
                var partials = 0
                samples.chunked(16000).forEachIndexed { i, chunk ->
                    stream.append(chunk)
                    val start = System.nanoTime()
                    stream.poll()?.let { update ->
                        if (update.text.isNotBlank()) partials++
                        Log.i("FumoSpeechLatency", "stream audioMs=${(i+1)*1000} pollMs=${(System.nanoTime()-start)/1e6} text=${update.text}")
                    }
                }
                assertTrue("Must produce text during recording", partials > 0)
                stream.finishInput()
                val start = System.nanoTime()
                var final: SpeechUpdate
                do { final = requireNotNull(stream.poll()) } while (!final.isFinal)
                assertTrue(final.text.isNotBlank())
                args.getString("expectedPhrase")?.let { phrase ->
                    assertTrue("Offline transcript must contain $phrase: ${results.last()}", results.last().contains(phrase))
                    assertTrue("Final streaming transcript must contain $phrase: ${final.text}", final.text.contains(phrase))
                }
                Log.i("FumoSpeechLatency", "finalizeMs=${(System.nanoTime()-start)/1e6} text=${final.text}")
            }
        }
    }
}
