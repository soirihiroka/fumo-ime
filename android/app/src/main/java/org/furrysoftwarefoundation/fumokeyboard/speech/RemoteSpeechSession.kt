package org.furrysoftwarefoundation.fumokeyboard.speech

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.RemoteException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.withTimeout
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.Precision
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/** Cancellable IPC only: the keyboard never waits directly in native inference. */
internal class RemoteSpeechSession(
    private val context: Context,
    private val serviceClass: Class<out SpeechWorkerService> = SpeechWorkerService::class.java,
    private val pollTimeoutMs: Long = 60_000,
    private val qnnTestCacheNamespace: String? = null,
) : AutoCloseable {
    data class Update(
        val text: String,
        val isFinal: Boolean,
        val npuUsed: Long,
        val npuDevice: String,
        val backend: Backend? = null,
        val qnnEncoderRuns: Long = 0,
        val cpuEncoderRuns: Long = 0,
        val qnnCacheHits: Long = 0,
        val qnnCacheMisses: Long = 0,
        val qnnCompiledSessionNs: Long = 0,
        val qnnCachedSessionNs: Long = 0,
        val qnnFallbackReason: String = "",
    )

    private val connected = CompletableDeferred<Messenger>()
    private val pending = ConcurrentHashMap<Int, CompletableDeferred<Bundle>>()
    private val nextId = AtomicInteger(1)

    @Volatile
    private var remote: Messenger? = null

    @Volatile
    private var failure: Exception? = null
    private var bound = false
    private var closed = false
    private val died = CompletableDeferred<Unit>()
    var workerPid: Int = 0
        private set
    private val incoming = Messenger(Handler(Looper.getMainLooper()) { message ->
        val error = message.data.getString("error")
        if (error != null) fail(IllegalStateException(error))
        else pending.remove(message.arg1)?.complete(message.data)
        true
    })
    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            try {
                binder.linkToDeath({ died.complete(Unit) }, 0)
            } catch (error: RemoteException) {
                died.complete(Unit); fail(error); unbind(); return
            }
            val messenger = Messenger(binder)
            if (closed) {
                runCatching { messenger.send(Message.obtain(null, SpeechWire.CANCEL)) }
                unbind()
                return
            }
            remote = messenger
            connected.complete(messenger)
        }

        override fun onServiceDisconnected(name: ComponentName) {
            died.complete(Unit)
            fail(IllegalStateException("Speech worker stopped. Tap the microphone to retry."))
            if (closed) unbind()
        }

        override fun onBindingDied(name: ComponentName) = onServiceDisconnected(name)
        override fun onNullBinding(name: ComponentName) = onServiceDisconnected(name)
    }

    private fun fail(error: Exception) {
        failure = error
        connected.completeExceptionally(error)
        pending.values.forEach { it.completeExceptionally(error) }
        pending.clear()
    }

    private suspend fun connect() {
        check(!bound && !closed)
        // Do not bind a new session to a process still handling the previous CANCEL.
        retiring[serviceClass]?.let { withTimeout(5_000) { it.await() } }
        check(!closed) { "Speech session closed" }
        bound =
            context.bindService(Intent(context, serviceClass), connection, Context.BIND_AUTO_CREATE)
        check(bound) { "Could not bind speech worker" }
        withTimeout(10_000) { connected.await() }
    }

    data class ProbeResult(val device: String, val error: String, val capabilities: String,
                           val qnnDevice: String = "", val qnnError: String = "")

    suspend fun probeHexagon(): ProbeResult {
        connect()
        val result = request(SpeechWire.PROBE_HEXAGON, timeoutMs = 20_000)
        return ProbeResult(
            result.getString("device").orEmpty(),
            result.getString("probeError").orEmpty(),
            result.getString("capabilities").orEmpty(),
            result.getString("qnnDevice").orEmpty(),
            result.getString("qnnError").orEmpty()
        )
    }

    suspend fun start(
        model: ModelId,
        language: Language,
        backend: Backend,
        text: String,
        precision: Precision = Precision.AUTO
    ) {
        connect()
        workerPid = request(SpeechWire.START, Bundle().apply {
            putString("model", model.name); putString("language", language.name)
            putString("precision", precision.name); putString(
            "backend",
            backend.name
        ); putString("context", text)
            qnnTestCacheNamespace?.let { putString("qnnTestCacheNamespace", it) }
        }, 10_000).getInt("pid")
    }

    fun append(samples: List<Float>) {
        failure?.let { throw it }
        check(samples.size <= 16_000) { "Audio IPC frame is too large" }
        requireNotNull(remote).send(Message.obtain(null, SpeechWire.APPEND).apply {
            data = Bundle().apply { putFloatArray("samples", samples.toFloatArray()) }
        })
    }

    suspend fun finishInput() {
        request(SpeechWire.FINISH, timeoutMs = 5_000)
    }

    suspend fun poll(): Update? {
        val data = request(SpeechWire.POLL, timeoutMs = pollTimeoutMs)
        return if (data.getBoolean("present")) Update(
            data.getString("text").orEmpty(),
            data.getBoolean("final"),
            data.getLong("npuUsed"),
            data.getString("npuDevice").orEmpty(),
            data.getString("backend")?.let { runCatching { Backend.valueOf(it) }.getOrNull() },
            data.getLong("qnnEncoderRuns"), data.getLong("cpuEncoderRuns"),
            data.getLong("qnnCacheHits"), data.getLong("qnnCacheMisses"),
            data.getLong("qnnCompiledSessionNs"), data.getLong("qnnCachedSessionNs"),
            data.getString("qnnFallbackReason").orEmpty(),
        ) else null
    }

    private suspend fun request(code: Int, data: Bundle = Bundle(), timeoutMs: Long): Bundle {
        failure?.let { throw it }
        val id = nextId.getAndIncrement()
        val result = CompletableDeferred<Bundle>()
        pending[id] = result
        try {
            requireNotNull(remote).send(
                Message.obtain(null, code, id, 0).apply { this.data = data; replyTo = incoming })
            return withTimeout(timeoutMs) { result.await() }
        } finally {
            pending.remove(id)
        }
    }

    override fun close() {
        if (closed) return
        closed = true
        if (bound) retiring[serviceClass] = died
        runCatching { remote?.send(Message.obtain(null, SpeechWire.CANCEL)) }
        fail(CancellationException("Speech session closed"))
        // An in-flight bind must deliver its binder before we can observe death.
        // The late callback retires it without ever starting native inference.
        if (remote != null || died.isCompleted) unbind()
        remote = null
    }

    /** Confirms the isolated process released native driver/file locks. */
    suspend fun awaitTermination() { withTimeout(5_000) { died.await() } }

    private fun unbind() {
        if (bound) {
            bound = false; runCatching { context.unbindService(connection) }
        }
    }

    companion object {
        private val retiring = ConcurrentHashMap<Class<out SpeechWorkerService>, Deferred<Unit>>()
    }
}
