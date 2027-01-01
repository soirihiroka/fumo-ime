package org.furrysoftwarefoundation.fumokeyboard.speech

import android.app.Service
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import uniffi.ime_bindings.speechEngine
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.Precision
import uniffi.ime_speech.SpeechEngine
import uniffi.ime_speech.SpeechStream
import uniffi.ime_speech.SpeechUpdate
import uniffi.ime_speech.use
import java.io.File
import java.util.concurrent.Executors

internal object SpeechWire {
    const val START = 1
    const val APPEND = 2
    const val FINISH = 3
    const val POLL = 4
    const val CANCEL = 5
    const val PROBE_HEXAGON = 6
}

/** A blocked native driver can be terminated without killing the keyboard process. */
open class SpeechWorkerService : Service() {
    private val main = Handler(Looper.getMainLooper())
    private val inference = Executors.newSingleThreadExecutor()
    private var stream: SpeechStream? = null
    private var engine: SpeechEngine? = null
    private var client: Messenger? = null
    private var started = false
    private var requestedBackend = Backend.AUTO
    private var preparationFallback = ""
    private val incoming = Messenger(Handler(Looper.getMainLooper()) { message ->
        if (message.what == SpeechWire.CANCEL) {
            terminate()
        } else {
            try {
                receive(message)
            } catch (error: Exception) {
                reply(message.arg1, error = error.message ?: "Speech worker failed")
            }
        }
        true
    })

    override fun onBind(intent: Intent): IBinder = incoming.binder
    override fun onUnbind(intent: Intent): Boolean {
        // Do not call native Drop here: a driver may hold the engine lock forever.
        terminate()
        return false
    }

    private fun terminate() {
        android.os.Process.killProcess(android.os.Process.myPid())
    }

    protected open fun poll(current: SpeechStream): SpeechUpdate? = current.poll()
    private fun reply(id: Int, data: Bundle = Bundle(), error: String? = null) {
        if (error != null) data.putString("error", error)
        runCatching { client?.send(Message.obtain(null, 0, id, 0).apply { this.data = data }) }
    }

    private fun receive(message: Message) {
        val id = message.arg1
        val data = message.data
        when (message.what) {
            SpeechWire.PROBE_HEXAGON -> {
                check(!started)
                started = true
                client = requireNotNull(message.replyTo)
                inference.execute {
                    try {
                        val result = speechEngine(
                            File(
                                noBackupFilesDir,
                                "speech-models"
                            ).absolutePath
                        ).use { probe ->
                            val qnn = runCatching {
                                QnnRuntime.prepare(this@SpeechWorkerService)
                                probe.qnnDevice()
                            }
                            val capabilities = runCatching { probe.acceleratorCapabilities() }.getOrDefault(emptyList())
                            val description = buildString {
                                append("NNAPI driver queries, not full-model validation. Dense shapes: 128 rows, 320 inputs, 1280 outputs.\n")
                                for (device in capabilities) {
                                    append("\n${device.name} · type ${device.deviceType} · feature ${device.featureLevel} · driver ${device.version}\n")
                                    for (op in device.operations) append("${op.operation} ${op.precision}: ${if (op.error.isNotBlank()) op.error else if (op.supported) "reported supported" else "reported unsupported"}\n")
                                }
                                append("\nQNN HTP plugin device discovery (not speech graph validation): ")
                                append(qnn.getOrElse { it.message ?: it.toString() })
                                append("\nNNAPI and QNN are separate runtimes. QNN graph assignment is checked when a speech model loads.\n")
                            }
                            val execution = runCatching { probe.hexagonDevice() }
                            Bundle().apply {
                                putString("capabilities", description)
                                putString("qnnDevice", qnn.getOrDefault(""))
                                putString("qnnError", qnn.exceptionOrNull()?.message.orEmpty())
                                putString("device", execution.getOrDefault(""))
                                putString(
                                    "probeError",
                                    execution.exceptionOrNull()?.message.orEmpty()
                                )
                            }
                        }
                        main.post { reply(id, result) }
                    } catch (error: Exception) {
                        main.post { reply(id, error = error.message ?: "Hexagon probe failed") }
                    }
                }
            }

            SpeechWire.START -> {
                check(!started) { "Speech worker already has a session" }
                started = true
                client = requireNotNull(message.replyTo)
                val model = ModelId.valueOf(requireNotNull(data.getString("model")))
                val language = Language.valueOf(requireNotNull(data.getString("language")))
                val precision = Precision.valueOf(requireNotNull(data.getString("precision")))
                val backend = Backend.valueOf(requireNotNull(data.getString("backend")))
                requestedBackend = backend
                val cacheNamespace = data.getString("qnnTestCacheNamespace")?.also {
                    val allowTestCache = applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0 ||
                        packageName == "org.furrysoftwarefoundation.fumokeyboard.releasecheck"
                    check(allowTestCache &&
                        it.matches(Regex("test-[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}"))) {
                        "Isolated QNN test cache requires a debug or releaseCheck build and UUID namespace"
                    }
                }
                inference.execute {
                    try {
                        var effectiveBackend = backend
                        val effectivePrecision = if (backend == Backend.QNN) Precision.AUTO else precision
                        if (backend == Backend.QNN) {
                            if (model != ModelId.ENGLISH_TINY) {
                                effectiveBackend = Backend.ONNX
                                preparationFallback = "Experimental QNN encoder supports English Tiny only"
                            } else try {
                                QnnRuntime.prepareEncoder(this@SpeechWorkerService,
                                    File(noBackupFilesDir, "speech-models/moonshine-streaming-tiny"))
                                cacheNamespace?.let {
                                    android.system.Os.setenv("FUMO_QNN_CONTEXT_CACHE",
                                        File(noBackupFilesDir, "qnn-context/tests/$it").absolutePath, true)
                                }
                            } catch (error: Exception) {
                                effectiveBackend = Backend.ONNX
                                preparationFallback = error.message ?: "QNN preparation unavailable"
                                android.util.Log.w("FumoSpeechQnn", "Using original ONNX CPU after accelerator preparation failed", error)
                            }
                        }
                        val nextEngine =
                            speechEngine(File(noBackupFilesDir, "speech-models").absolutePath)
                        val next = nextEngine.stream(model, language, effectiveBackend, effectivePrecision)
                        next.setContext(data.getString("context").orEmpty())
                        main.post {
                            engine = nextEngine; stream = next; reply(
                            id,
                            Bundle().apply { putInt("pid", android.os.Process.myPid()) })
                        }
                    } catch (error: Exception) {
                        main.post { reply(id, error = error.message ?: "Could not start speech") }
                    }
                }
            }

            SpeechWire.APPEND -> requireNotNull(stream).append(requireNotNull(data.getFloatArray("samples")).toList())
            SpeechWire.FINISH -> {
                requireNotNull(stream).finishInput(); reply(id)
            }

            SpeechWire.POLL -> {
                val current = requireNotNull(stream)
                inference.execute {
                    try {
                        val update = poll(current)
                        val result = Bundle().apply {
                            putBoolean("present", update != null)
                            if (update != null) engine?.hexagonStats()?.let { stats ->
                                putLong("npuUsed", stats.used.toLong())
                                putString("npuDevice", stats.device)
                            }
                            if (update != null) {
                                if (requestedBackend == Backend.QNN) engine?.qnnGraphStats()?.let { stats ->
                                    putString("backend", if (stats.ownerQnnEncoderRuns > 0uL) Backend.QNN.name else Backend.ONNX.name)
                                    putLong("qnnEncoderRuns", stats.ownerQnnEncoderRuns.toLong())
                                    putLong("cpuEncoderRuns", stats.ownerCpuEncoderRuns.toLong())
                                    putLong("qnnCacheHits", stats.contextCacheHits.toLong())
                                    putLong("qnnCacheMisses", stats.contextCacheMisses.toLong())
                                    putLong("qnnCompiledSessionNs", stats.compiledSessionNs.toLong())
                                    putLong("qnnCachedSessionNs", stats.cachedSessionNs.toLong())
                                    putString("qnnFallbackReason", preparationFallback.ifEmpty { stats.fallbackReason })
                                }
                                putString("text", update.text)
                                putBoolean("final", update.isFinal)
                            }
                        }
                        main.post { reply(id, result) }
                    } catch (error: Exception) {
                        main.post { reply(id, error = error.message ?: "Transcription failed") }
                    }
                }
            }
        }
    }
}

/** Probing cannot interrupt an active recognition worker. */
class SpeechProbeService : SpeechWorkerService()
