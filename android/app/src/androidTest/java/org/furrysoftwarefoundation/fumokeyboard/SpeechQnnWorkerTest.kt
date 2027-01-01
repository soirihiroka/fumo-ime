package org.furrysoftwarefoundation.fumokeyboard

import android.os.SystemClock
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.*
import org.furrysoftwarefoundation.fumokeyboard.speech.RemoteSpeechSession
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.Precision
import java.io.File
import java.util.UUID

/** Explicit physical HTP tests. UUID caches never replace users' compiled caches. */
class SpeechQnnWorkerTest {
    private fun enabled() = assumeTrue(
        InstrumentationRegistry.getArguments().getString("enableQnnSpeechTest") == "true")

    private data class Run(val update: RemoteSpeechSession.Update, val pid: Int, val elapsedNs: Long)

    private suspend fun recognize(backend: Backend, namespace: String): Run {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val audio = speechTestAudio(context)
        return withContext(Dispatchers.Main) {
            val worker = RemoteSpeechSession(context, qnnTestCacheNamespace = namespace)
            try {
                val start = SystemClock.elapsedRealtimeNanos()
                // A saved CPU FP32 preference must not force QNN's managed
                // precision; normal backend preferences remain untouched.
                worker.start(ModelId.ENGLISH_TINY, Language.LATIN, backend, "",
                    if (backend == Backend.QNN) Precision.FLOAT32 else Precision.AUTO)
                val pid = worker.workerPid
                var partial = false
                for (chunk in audio.chunked(16000)) {
                    worker.append(chunk)
                    if (!worker.poll()?.text.isNullOrBlank()) partial = true
                }
                assertTrue("Keep progressive recognition", partial)
                worker.finishInput()
                val final = withTimeout(20_000) {
                    var update = worker.poll()
                    while (update?.isFinal != true) update = worker.poll()
                    requireNotNull(update)
                }
                val elapsed = SystemClock.elapsedRealtimeNanos() - start
                Log.i("FumoSpeechQnn", JSONObject().put("scope", "Android 1s append/poll replay, not real-time capture")
                    .put("backend", backend.name).put("pid", pid).put("elapsedNs", elapsed)
                    .put("qnnRuns", final.qnnEncoderRuns).put("cpuEncoderRuns", final.cpuEncoderRuns)
                    .put("cacheHits", final.qnnCacheHits).put("cacheMisses", final.qnnCacheMisses)
                    .put("compiledSessionNs", final.qnnCompiledSessionNs).put("cachedSessionNs", final.qnnCachedSessionNs).toString())
                Run(final, pid, elapsed)
            } finally {
                worker.close(); worker.awaitTermination()
            }
        }
    }

    @Test fun completeSpeechUsesHtpAndReopensItsCacheInAnotherWorker() = runBlocking {
        enabled()
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val namespace = "test-${UUID.randomUUID()}"
        val owned = File(context.noBackupFilesDir, "qnn-context/tests/$namespace")
        assertFalse(owned.exists())
        try {
            val cpu = recognize(Backend.ONNX, namespace)
            val first = recognize(Backend.QNN, namespace)
            val cached = recognize(Backend.QNN, namespace)
            assertEquals(cpu.update.text, first.update.text)
            assertEquals(first.update.text, cached.update.text)
            assertNotEquals(first.pid, cached.pid)
            for (run in listOf(first, cached)) {
                assertEquals(Backend.QNN, run.update.backend)
                assertTrue("Require consumed HTP results", run.update.qnnEncoderRuns > 0)
                assertEquals("These real windows fit the supported encoder domain", 0L, run.update.cpuEncoderRuns)
            }
            assertTrue("First-use compilation must be visible", first.update.qnnCacheMisses > 0)
            assertTrue(first.update.qnnCompiledSessionNs > 0)
            assertTrue("A new worker must reuse verified disk contexts", cached.update.qnnCacheHits > 0)
            assertEquals(0L, cached.update.qnnCacheMisses)
            assertEquals(0L, cached.update.qnnCompiledSessionNs)
            assertTrue(cached.update.qnnCachedSessionNs > 0)
        } finally {
            if (owned.exists()) assertTrue("Delete only this test's UUID cache", owned.deleteRecursively())
        }
    }

    @Test fun cancellationDuringRealContextPreparationReleasesLocksAndRecovers() = runBlocking {
        enabled()
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val namespace = "test-${UUID.randomUUID()}"
        val owned = File(context.noBackupFilesDir, "qnn-context/tests/$namespace")
        assertFalse(owned.exists())
        try {
            withContext(Dispatchers.Main) {
                val worker = RemoteSpeechSession(context, qnnTestCacheNamespace = namespace)
                try {
                    worker.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.QNN, "")
                    // The initial one-second chunk can return without an
                    // encoder window. Supply the full public recording so
                    // this poll necessarily reaches real lazy preparation.
                    speechTestAudio(context).chunked(16000).forEach(worker::append)
                    val pending = async { runCatching { worker.poll() } }
                    withTimeout(10_000) {
                        while (owned.listFiles().orEmpty().none { it.name.startsWith(".stage-") }) {
                            assertFalse("Wait for actual preparation, not a completed call", pending.isCompleted)
                            delay(5)
                        }
                    }
                    assertFalse(pending.isCompleted)
                    val closeStart = SystemClock.elapsedRealtime()
                    worker.close()
                    assertTrue("Cancellation must not wait on native compilation", SystemClock.elapsedRealtime() - closeStart < 1000)
                    withTimeout(3_000) { assertTrue(pending.await().isFailure) }
                    worker.awaitTermination()
                } finally { worker.close(); worker.awaitTermination() }
            }
            val recovered = recognize(Backend.QNN, namespace)
            assertEquals(Backend.QNN, recovered.update.backend)
            assertTrue(recovered.update.qnnEncoderRuns > 0)
            assertTrue(recovered.update.text.contains("foolishness"))
        } finally {
            if (owned.exists()) assertTrue("Delete only this test's UUID cache", owned.deleteRecursively())
        }
    }
}
