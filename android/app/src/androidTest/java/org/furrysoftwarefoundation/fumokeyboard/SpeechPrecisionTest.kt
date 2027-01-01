package org.furrysoftwarefoundation.fumokeyboard

import android.content.Context
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first
import org.furrysoftwarefoundation.fumokeyboard.speech.SpeechRepository
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_speech.*

class SpeechPrecisionTest {
    @Test fun modelPrecisionIsIndependentAndPersisted() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val repository = SpeechRepository.get(context)
        withTimeout(30_000) { repository.state.first { !it.npuChecking && !it.gpuChecking } }
        val before = repository.state.value
        val english = ModelId.ENGLISH_TINY
        val japanese = ModelId.JAPANESE_TINY
        try {
            repository.selectBackend(Backend.AUTO)
            repository.selectPrecision(english, Precision.FLOAT32)
            repository.selectPrecision(japanese, Precision.AUTO)
            assertEquals(Precision.FLOAT32, repository.state.value.precision[english])
            assertEquals(Precision.AUTO, repository.state.value.precision[japanese])
            val preferences = context.getSharedPreferences("speech", Context.MODE_PRIVATE)
            assertEquals("FLOAT32", preferences.getString("precision_${english.name}", null))
            assertEquals("AUTO", preferences.getString("precision_${japanese.name}", null))
            repository.selectPrecision(english, Precision.FLOAT16)
            assertEquals("Unavailable precision must not be saved", Precision.FLOAT32, repository.state.value.precision[english])
            if (Backend.HEXAGON in before.backends) {
                repository.selectPrecision(japanese, Precision.INT8)
                assertEquals(Precision.INT8, repository.state.value.precision[japanese])
                assertEquals(Precision.FLOAT32, repository.state.value.precision[english])
            }
        } finally {
            repository.selectPrecision(english, before.precision[english] ?: Precision.AUTO)
            repository.selectPrecision(japanese, before.precision[japanese] ?: Precision.AUTO)
            repository.selectBackend(before.backend)
        }
    }
}
