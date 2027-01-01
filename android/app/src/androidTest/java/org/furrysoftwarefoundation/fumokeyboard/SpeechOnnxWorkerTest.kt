package org.furrysoftwarefoundation.fumokeyboard

import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.furrysoftwarefoundation.fumokeyboard.speech.RemoteSpeechSession
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId

/** Uses the downloaded English Tiny model and the eight-second reference fixture. */
class SpeechOnnxWorkerTest {
    @Test fun openingRepositoryKeepsAcceleratorProbesDeferred() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val repository = org.furrysoftwarefoundation.fumokeyboard.speech.SpeechRepository.get(context)
        val ready = withTimeout(5000) { repository.state.first { Backend.ONNX in it.backends && it.models.isNotEmpty() } }
        assertTrue("Dictation must not start a GPU capability probe", ready.gpuChecking)
        assertTrue("Dictation must not start an NPU capability probe", ready.npuChecking)
    }

    @Test fun automaticWorkerStreamsAndSurvivesCancelAndRestart() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val audio = speechTestAudio(context)
        withContext(Dispatchers.Main) {
            RemoteSpeechSession(context).use { cancelled ->
                cancelled.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.AUTO, "")
                cancelled.append(audio.take(16000))
            }
            repeat(2) {
                RemoteSpeechSession(context).use { worker ->
                    worker.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.AUTO, "")
                    assertNotEquals(android.os.Process.myPid(), worker.workerPid)
                    var partial = false
                    for (chunk in audio.chunked(16000)) {
                        worker.append(chunk)
                        if (!worker.poll()?.text.isNullOrBlank()) partial = true
                    }
                    assertTrue("Live transcript must arrive before finish", partial)
                    worker.finishInput()
                    val final = withTimeout(5000) {
                        var update = worker.poll()
                        while (update?.isFinal != true) update = worker.poll()
                        requireNotNull(update)
                    }
                    assertTrue(final.text, final.text.contains("foolishness"))
                }
            }
        }
    }
}
