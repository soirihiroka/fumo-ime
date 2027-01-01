package org.furrysoftwarefoundation.fumokeyboard.speech

import java.util.concurrent.CountDownLatch
import uniffi.ime_speech.SpeechStream
import uniffi.ime_speech.SpeechUpdate

/** Debug-only fault injection: behaves like a native driver that never returns. */
class BlockedSpeechWorkerService : SpeechWorkerService() {
    override fun poll(current: SpeechStream): SpeechUpdate? {
        CountDownLatch(1).await()
        error("Unreachable")
    }
}
