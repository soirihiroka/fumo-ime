package org.furrysoftwarefoundation.fumokeyboard

import android.util.Log
import org.junit.Test
import org.junit.Assert.assertTrue
import uniffi.ime_bindings.InputEngine
import uniffi.ime_bindings.defaultSettings
import uniffi.ime_core.*
import uniffi.ime_engine.Request
import uniffi.ime_engine.Response
import java.util.Locale

/** Direct on-device engine calls; includes UniFFI serialization, excludes UI/queue delay. */
class InputLatencyTest {
    @Test fun measuredTypingAndDeletion() {
        InputEngine(null).use { engine ->
            engine.request(Request.Configure(defaultSettings().copy(candidateCount = 48u)))
            for ((language, tag, text) in listOf(
                Triple(Language.LATIN, "en-US", "actuallykeyboard"),
                Triple(Language.JAPANESE, "ja-JP", "nihongonyuuryoku"),
                Triple(Language.CHINESE, "zh-CN", "zhongwenshurufa"),
            )) {
                engine.request(Request.Start(language, Session(1, EditorKind.TEXT, true, false, Locale.forLanguageTag(tag), false, "", "", true, true)))
                val samples = mutableListOf<Double>()
                repeat(2) {
                    val actions = text.map { Action.Text(it.toString(), -1, -1) } + text.map { Action.Delete }
                    for (action in actions) {
                        val start = System.nanoTime()
                        assertTrue(engine.request(Request.Input(action)) is Response.Update)
                        samples += (System.nanoTime() - start) / 1_000_000.0
                    }
                }
                samples.sort()
                val result = "$language count=${samples.size} candidates=48 p50=${samples[samples.size/2]} p95=${samples[samples.size*95/100]} max=${samples.last()} ms"
                Log.i("FumoLatency", result)
                println(result)
            }
        }
    }
}
