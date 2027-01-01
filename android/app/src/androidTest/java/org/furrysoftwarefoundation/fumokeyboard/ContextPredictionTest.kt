package org.furrysoftwarefoundation.fumokeyboard

import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.bridge.NeuralPrediction
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.junit.Assert.*
import org.junit.Test

/** Requires utils/setup_prediction.py --device SERIAL; all inference is local. */
class ContextPredictionTest {
    @Test fun multilingualHintsAndCachedContext() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val start = System.nanoTime()
        requireNotNull(NeuralPrediction.openIfInstalled(context)).use { model ->
            Log.i("FumoPrediction", "loadMs=${(System.nanoTime()-start)/1e6}")
            for ((language, text) in listOf(
                InputLanguage.LATIN to "I would like to",
                InputLanguage.JAPANESE to "今日はとてもいい",
                InputLanguage.CHINESE to "今天天气很好，我们",
            )) {
                val begin = System.nanoTime()
                val hints = model.suggest(text, language)
                assertEquals(3, hints.size)
                assertEquals(hints, model.suggest(text, language))
                assertTrue(hints.all { word -> word.all { it.isLetterOrDigit() || it in "'-’" } })
                if (language == InputLanguage.LATIN) assertTrue(hints.any { it in listOf("know", "be", "see") })
                else assertTrue(hints.all { it.any { ch -> ch.code > 127 } })
                Log.i("FumoPrediction", "$language elapsedMs=${(System.nanoTime()-begin)/1e6} hints=$hints")
            }
        }
    }
    @Test fun supersededInferenceResetsRecurrentState() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        requireNotNull(NeuralPrediction.openIfInstalled(context)).use { model ->
            val expected = model.suggest("I would like to", InputLanguage.LATIN)
            var calls = 0
            try {
                model.suggest("A completely different sentence with enough tokens", InputLanguage.LATIN,
                    shouldContinue = { ++calls < 3 })
                fail("Superseded inference continued")
            } catch (expectedCancellation: IllegalStateException) {
                assertEquals("Prediction superseded", expectedCancellation.message)
            }
            assertEquals(expected, model.suggest("I would like to", InputLanguage.LATIN))
        }
    }
}
