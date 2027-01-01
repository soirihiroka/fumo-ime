package org.furrysoftwarefoundation.fumokeyboard

import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.*
import org.furrysoftwarefoundation.fumokeyboard.speech.*
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId

class SpeechWorkerRecoveryTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test fun nativeErrorDoesNotPreventANewSession() = runBlocking {
        withContext(Dispatchers.Main) {
            RemoteSpeechSession(context).use { worker ->
                worker.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.CPU, "")
                worker.append(listOf(Float.NaN))
                assertTrue(runCatching { worker.poll() }.isFailure)
            }
            verifyFreshSession()
        }
    }

    @Test fun cancellingDuringBindDoesNotKillTheNextSession() = runBlocking {
        withContext(Dispatchers.Main) {
            repeat(4) {
                val connecting = RemoteSpeechSession(context)
                val start = launch(start = CoroutineStart.UNDISPATCHED) {
                    connecting.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.CPU, "")
                }
                start.cancel()
                connecting.close()
                start.join()
                verifyFreshSession()
            }
        }
    }

    @Test fun hungInferenceCanBeCancelledAndAnotherSessionFinishes() = runBlocking {
        withContext(Dispatchers.Main) {
            val blocked = RemoteSpeechSession(context, BlockedSpeechWorkerService::class.java)
            try {
                blocked.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.CPU, "")
                assertNotEquals(android.os.Process.myPid(), blocked.workerPid)
                val pending = async { runCatching { blocked.poll() } }
                delay(300)
                assertFalse(pending.isCompleted)
                blocked.close()
                withTimeout(3_000) { assertTrue(pending.await().isFailure) }
            } finally { blocked.close() }
            verifyFreshSession()
        }
    }

    @Test fun timedOutInferenceCanBeReplacedWithoutKillingKeyboard() = runBlocking {
        withContext(Dispatchers.Main) {
            val blocked = RemoteSpeechSession(context, BlockedSpeechWorkerService::class.java, 300)
            try {
                blocked.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.CPU, "")
                val failure = runCatching { blocked.poll() }.exceptionOrNull()
                assertTrue(failure is TimeoutCancellationException)
            } finally { blocked.close() }
            verifyFreshSession()
        }
    }

    private suspend fun verifyFreshSession() {
        repeat(2) {
            RemoteSpeechSession(context).use { next ->
                next.start(ModelId.ENGLISH_TINY, Language.LATIN, Backend.CPU, "")
                next.append(List(1600) { 0f })
                next.finishInput()
                val update = withTimeout(5_000) { next.poll() }
                assertNotNull(update)
                assertTrue(requireNotNull(update).isFinal)
                assertEquals("", update.text)
            }
        }
    }
}
