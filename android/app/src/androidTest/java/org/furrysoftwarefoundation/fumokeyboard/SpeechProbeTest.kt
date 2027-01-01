package org.furrysoftwarefoundation.fumokeyboard

import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.*
import org.furrysoftwarefoundation.fumokeyboard.speech.RemoteSpeechSession
import org.furrysoftwarefoundation.fumokeyboard.speech.SpeechProbeService
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId

class SpeechProbeTest {
    @Test fun probeIsIsolatedFromAnActiveSpeechSession() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val supported = InstrumentationRegistry.getArguments().getString("hexagonSupported") == "true"
        withContext(Dispatchers.Main) {
            RemoteSpeechSession(context).use { worker ->
                worker.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.CPU, "")
                repeat(2) {
                    val probe = runCatching {
                        RemoteSpeechSession(context, SpeechProbeService::class.java).use { it.probeHexagon() }
                    }
                    val result = probe.getOrThrow()
                    assertTrue(result.capabilities.contains("NNAPI driver queries"))
                    if (supported) { assertTrue(result.device.contains("qti-")); assertTrue(result.error.isEmpty()) }
                    else assertTrue("Device must report unsupported instead of silently using CPU", result.error.isNotEmpty())
                }
                worker.finishInput()
                assertTrue(requireNotNull(worker.poll()).isFinal)
            }
        }
    }
}
