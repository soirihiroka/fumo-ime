package org.furrysoftwarefoundation.fumokeyboard.speech

import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.ime_bindings.speechEngine
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.DownloadProgress
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.ModelInfo
import uniffi.ime_speech.Precision
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean

/** Android storage/lifecycle adapter. Models, downloads and recognition live in Rust. */
class SpeechRepository private constructor(private val context: Context) {
    private val preferences = context.getSharedPreferences("speech", Context.MODE_PRIVATE)
    private val engine = speechEngine(File(context.noBackupFilesDir, "speech-models").absolutePath)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val downloads = mutableMapOf<ModelId, AtomicBoolean>()
    private val mutable = MutableStateFlow(
        SpeechModels(
            selected = Language.entries.associateWith { language ->
                ModelId.entries.find {
                    it.name == preferences.getString(
                        "model_${language.name}",
                        null
                    )
                }
            },
            precision = ModelId.entries.associateWith { model ->
                Precision.entries.find {
                    it.name == preferences.getString(
                        "precision_${model.name}",
                        null
                    )
                } ?: Precision.AUTO
            },
            backend = Backend.entries.find { it.name == preferences.getString("backend", null) }
                ?: Backend.AUTO,
        ))
    val state = mutable.asStateFlow()

    init {
        scope.launch {
            refreshModels()
            if (engine.onnxAvailable()) mutable.update { it.copy(backends = (it.backends + Backend.ONNX).distinct()) }
        }
    }

    private val acceleratorsChecked = AtomicBoolean(false)

    /** Capability probes belong to model settings, not first-use dictation. */
    fun checkAccelerators() {
        if (!acceleratorsChecked.compareAndSet(false, true)) return
        scope.launch {
            runCatching { engine.vulkanDevice() }
                .onSuccess { adapter ->
                    android.util.Log.i("FumoSpeechGpu", "Vulkan compute probe passed: $adapter")
                    mutable.update {
                        it.copy(
                            backends = (it.backends + Backend.VULKAN).distinct(),
                            gpuChecking = false,
                            gpuDetails = adapter
                        )
                    }
                }
                .onFailure { error ->
                    android.util.Log.e("FumoSpeechGpu", "Vulkan compute probe failed", error)
                    mutable.update {
                        it.copy(
                            backends = it.backends - Backend.VULKAN,
                            gpuChecking = false,
                            gpuDetails = error.message ?: error.toString()
                        )
                    }
                }
        }; scope.launch {
            runCatching {
                withContext(Dispatchers.Main) {
                    RemoteSpeechSession(
                        context.applicationContext,
                        SpeechProbeService::class.java
                    ).use { it.probeHexagon() }
                }
            }
                .onSuccess { probe ->
                    mutable.update {
                        it.copy(
                            backends = (if (probe.error.isEmpty() && probe.device.isNotEmpty())
                                (it.backends + Backend.HEXAGON).distinct() else it.backends - Backend.HEXAGON)
                                .let { backends -> if (probe.qnnDevice.isNotEmpty()) (backends + Backend.QNN).distinct() else backends - Backend.QNN },
                            npuChecking = false,
                            npuDetails = probe.error.ifEmpty { probe.device },
                            capabilityDetails = probe.capabilities,
                            qnnDetails = probe.qnnDevice.ifEmpty { probe.qnnError },
                        )
                    }
                }
                .onFailure { error ->
                    mutable.update {
                        it.copy(
                            npuChecking = false,
                            npuDetails = error.message ?: error.toString()
                        )
                    }
                }
        }
    }

    @Synchronized
    private fun refreshModels() {
        val models = engine.models()
        val selected = Language.entries.associateWith { language ->
            val installed = models.filter { it.installed && language in it.languages }
            installed.firstOrNull { it.id == state.value.selected[language] }?.id
                ?: installed.firstOrNull()?.id
        }
        preferences.edit().apply {
            selected.forEach { (language, id) ->
                if (id == null) remove("model_${language.name}") else putString(
                    "model_${language.name}",
                    id.name
                )
            }
        }.apply()
        mutable.update { it.copy(models = models, selected = selected) }
    }

    @Synchronized
    fun select(id: ModelId) {
        val model = state.value.models.firstOrNull { it.id == id && it.installed } ?: return
        val language = model.languages.single()
        preferences.edit().putString("model_${language.name}", id.name).apply()
        mutable.update { it.copy(selected = it.selected + (language to id)) }
    }

    val modelLicenseAccepted: Boolean
        get() = preferences.getBoolean("moonshine_streaming_mit_v1", false)

    fun acceptModelLicense() {
        preferences.edit().putBoolean("moonshine_streaming_mit_v1", true).apply()
    }

    @Synchronized
    fun download(id: ModelId) {
        if (!modelLicenseAccepted || id in downloads || id in state.value.removing) return
        val cancelled = AtomicBoolean(false)
        downloads[id] = cancelled
        mutable.update {
            it.copy(
                downloading = it.downloading + (id to 0f),
                downloadMessages = it.downloadMessages - id
            )
        }
        scope.launch {
            val result = runCatching {
                engine.download(id, object : DownloadProgress {
                    override fun update(downloaded: ULong, total: ULong): Boolean {
                        mutable.update { it.copy(downloading = it.downloading + (id to if (total == 0uL) 0f else downloaded.toFloat() / total.toFloat())) }
                        return !cancelled.get()
                    }
                })
            }
            synchronized(this@SpeechRepository) {
                refreshModels()
                downloads.remove(id)
                val message =
                    if (cancelled.get()) "Download cancelled" else result.exceptionOrNull()?.message.orEmpty()
                mutable.update {
                    it.copy(
                        downloading = it.downloading - id,
                        downloadMessages = it.downloadMessages + (id to message)
                    )
                }
                if (result.isSuccess && !cancelled.get()) select(id)
            }
        }
    }

    @Synchronized
    fun cancelDownload(id: ModelId) {
        downloads[id]?.set(true)
    }

    fun selectBackend(backend: Backend) {
        if (backend != Backend.AUTO && backend !in state.value.backends) return
        preferences.edit().putString("backend", backend.name).apply()
        mutable.update { it.copy(backend = backend) }
    }

    fun selectPrecision(model: ModelId, precision: Precision) {
        if (!state.value.precisionAvailable(precision)) return
        preferences.edit().putString("precision_${model.name}", precision.name).apply()
        mutable.update { it.copy(precision = it.precision + (model to precision)) }
    }

    @Synchronized
    fun remove(id: ModelId) {
        if (id in downloads || id in state.value.removing) return
        mutable.update { it.copy(removing = it.removing + id) }
        scope.launch {
            val result = runCatching { engine.remove(id) }
            synchronized(this@SpeechRepository) {
                refreshModels()
                mutable.update {
                    it.copy(
                        removing = it.removing - id,
                        message = result.exceptionOrNull()?.message.orEmpty()
                    )
                }
            }
        }
    }

    suspend fun modelFor(language: Language): ModelId? {
        // Discovery runs off the main thread. An empty initial catalog does not
        // mean that the user's downloaded model is missing.
        val loaded = state.first { it.models.isNotEmpty() }
        val supported = loaded.models.filter { it.installed && language in it.languages }
        return supported.firstOrNull { it.id == loaded.selected[language] }?.id
    }

    companion object {
        @Volatile
        private var instance: SpeechRepository? = null
        fun get(context: Context): SpeechRepository = instance ?: synchronized(this) {
            instance ?: SpeechRepository(context.applicationContext).also { instance = it }
        }
    }
}

data class SpeechModels(
    val models: List<ModelInfo> = emptyList(),
    val selected: Map<Language, ModelId?> = emptyMap(),
    val backend: Backend = Backend.AUTO,
    val precision: Map<ModelId, Precision> = emptyMap(),
    val backends: List<Backend> = listOf(Backend.CPU),
    val gpuChecking: Boolean = true,
    val gpuDetails: String = "",
    val npuChecking: Boolean = true,
    val npuDetails: String = "",
    val qnnDetails: String = "",
    val capabilityDetails: String = "",
    val downloading: Map<ModelId, Float> = emptyMap(),
    val downloadMessages: Map<ModelId, String> = emptyMap(),
    val removing: Set<ModelId> = emptySet(),
    val message: String = "",
) {
    fun precisionAvailable(value: Precision): Boolean = when (value) {
        Precision.AUTO -> true
        Precision.FLOAT32 -> backend !in listOf(Backend.HEXAGON, Backend.ONNX, Backend.QNN)
        Precision.FLOAT16 -> false // Driver support alone does not establish model correctness.
        Precision.INT8 -> backend in listOf(Backend.ONNX, Backend.QNN) || Backend.ONNX in backends && backend == Backend.AUTO || Backend.HEXAGON in backends && backend in listOf(Backend.AUTO, Backend.HEXAGON)
    }
}
