package org.furrysoftwarefoundation.fumokeyboard

import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.*
import org.furrysoftwarefoundation.fumokeyboard.speech.RemoteSpeechSession
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.Precision

/** Requires installed English Tiny and cache/speech-reference.wav. */
class SpeechWorkerTranscriptionTest {
    @Test fun workerStreamsReferenceAndRestarts() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val samples = speechTestAudio(context)
        val backend = when (InstrumentationRegistry.getArguments().getString("speechBackend", "cpu")) {
            "cpu" -> Backend.CPU
            "vulkan" -> Backend.VULKAN
            "auto" -> Backend.AUTO
            "hexagon" -> Backend.HEXAGON
            else -> error("Use cpu, vulkan, auto or hexagon")
        }
        val precision = if (InstrumentationRegistry.getArguments().getString("speechPrecision") == "int8") Precision.INT8 else Precision.AUTO
        withContext(Dispatchers.Main) {
            RemoteSpeechSession(context).use { worker ->
                worker.start(ModelId.ENGLISH_TINY, Language.LATIN, backend, "", precision)
                samples.take(32_000).chunked(1600).forEach(worker::append)
                var partial = requireNotNull(worker.poll())
                // The fixture begins with silence, which is emitted as an empty sealed chunk.
                repeat(4) {
                    if (partial.text.isBlank()) worker.poll()?.let { partial = it }
                }
                assertFalse(partial.isFinal)
                assertTrue(partial.text.isNotBlank())
                samples.drop(32_000).chunked(1600).forEach(worker::append)
                worker.finishInput()
                var update: RemoteSpeechSession.Update?
                do { update = worker.poll() } while (update?.isFinal != true)
                if (backend == Backend.HEXAGON || precision == Precision.INT8) {
                    assertTrue("NPU must contribute to the transcript", requireNotNull(update).npuUsed > 0)
                    android.util.Log.i("FumoSpeechTest", "Worker Hexagon device=${update?.npuDevice} used=${update?.npuUsed} text=${update?.text}")
                }
                assertEquals("The tribal chief then called for the boy and presented him with shifty pieces of gold.", update?.text)
            }
            RemoteSpeechSession(context).use { worker ->
                worker.start(ModelId.ENGLISH_TINY, Language.LATIN, backend, "", precision)
                worker.finishInput()
                assertTrue(requireNotNull(worker.poll()).isFinal)
            }
        }
    }
}
