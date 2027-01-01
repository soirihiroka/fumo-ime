package org.furrysoftwarefoundation.fumokeyboard.ime

import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.inputmethodservice.InputMethodService
import android.os.SystemClock
import android.os.Handler
import android.os.Looper
import android.provider.ContactsContract
import android.text.InputType
import android.view.KeyEvent
import android.view.KeyCharacterMap
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.InputMethodSubtype
import android.view.inputmethod.CompletionInfo
import androidx.core.view.WindowCompat
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat
import androidx.core.view.inputmethod.InputContentInfoCompat
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.retryWhen
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.furrysoftwarefoundation.fumokeyboard.MainActivity
import org.furrysoftwarefoundation.fumokeyboard.RecordingPermissionActivity
import org.furrysoftwarefoundation.fumokeyboard.StickerLibraryActivity
import org.furrysoftwarefoundation.fumokeyboard.audio.KeySoundPlayer
import org.furrysoftwarefoundation.fumokeyboard.bridge.NeuralPrediction
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustIme
import org.furrysoftwarefoundation.fumokeyboard.bridge.LanguageData
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.core.EditorInputKind
import org.furrysoftwarefoundation.fumokeyboard.core.EditorOperation
import org.furrysoftwarefoundation.fumokeyboard.core.EditorSession
import org.furrysoftwarefoundation.fumokeyboard.core.EngineUpdate
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.core.KeyAction
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardChoice
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardEngine
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardProfile
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardPanel
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardUiState
import org.furrysoftwarefoundation.fumokeyboard.core.LetterCase
import org.furrysoftwarefoundation.fumokeyboard.core.ShiftMode
import org.furrysoftwarefoundation.fumokeyboard.core.SymbolPage
import org.furrysoftwarefoundation.fumokeyboard.core.acceptsImage
import org.furrysoftwarefoundation.fumokeyboard.core.editorInputPolicy
import org.furrysoftwarefoundation.fumokeyboard.core.supportsImages
import org.furrysoftwarefoundation.fumokeyboard.data.BackspaceSwipeMode
import org.furrysoftwarefoundation.fumokeyboard.data.ClipboardHistory
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard
import org.furrysoftwarefoundation.fumokeyboard.data.ImageLibrary
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings
import uniffi.ime_bindings.characterDeletionCount
import uniffi.ime_bindings.wordDeletionCount
import java.util.concurrent.Executors

/** Android editor, permission and SurfaceView adapters for the Rust keyboard. */
class FumoInputMethodService : InputMethodService() {
    private var languageDataClosed = false
    private val languageDataActivation = LanguageDataActivation()
    private val languageActivationHandler = Handler.createAsync(Looper.getMainLooper())
    private var languageActivationPosted = false
    private var inputViewSession = 0L
    private var nativeModalBackDown = false
    private var nativePaletteDark:Boolean?=null
    private var nativePalette:uniffi.ime_render.Palette?=null
    private fun currentNativePalette():uniffi.ime_render.Palette {
        val dark=state.value.darkTheme
        if(nativePaletteDark!=dark || nativePalette==null) {
            nativePaletteDark=dark;nativePalette=org.furrysoftwarefoundation.fumokeyboard.settings.nativeKeyboardPalette(this,dark)
        }
        return requireNotNull(nativePalette)
    }
    private fun activateLanguageDataIfIdle() {
        if (languageDataClosed || !languageDataActivation.pendingFor(LanguageData.id(settings.currentKeyboard.locale)) ||
            languageActivationPosted) return
        languageActivationPosted = true
        // Complete the current main callback/editor operation first. This is
        // an ordering marker, never an elapsed-time debounce or polling loop.
        languageActivationHandler.post {
            languageActivationPosted = false
            if (languageDataClosed) return@post
            val pack = LanguageData.id(settings.currentKeyboard.locale)
            if (!languageDataActivation.pendingFor(pack)) return@post
            val view = inputView ?: return@post
            val current = state.value
            val idle = LanguageDataActivation.Idle(
                visible = isInputViewShown && currentInputEditorInfo != null && view.isAttachedToWindow &&
                    view.isShown && view.windowVisibility == View.VISIBLE,
                speech = speechEditor == null && !current.recording && !current.transcribing,
                decoder = !switchingLanguage,
                editor = editorDispatchConsumer?.isActive != true && editorDispatchQueue.size == 0 && pendingLanguageActions.size == 0,
                pointers = view.inputIdle && activeSwipeContacts.isEmpty() && !deleteHeld && swipeDeletion == null,
                compositionEmpty = current.composition.text.isEmpty(),
                mainKeyboard = !symbols && !showEmoji && current.panel == KeyboardPanel.NONE,
            )
            // The only extra native query is at a pending, otherwise-idle pack
            // activation boundary; regular keystrokes incur no new JNI work.
            if (idle.ready && !view.nativeModalActive() && languageDataActivation.consume(pack, idle))
                rebaseEngine(preserveExpectedSelections = true)
        }
    }
    private var settingsJob: Job? = null
    private var inputStateJob: Job? = null
    private var inlineStateJob: Job? = null

    private val workerExecutor =
        Executors.newSingleThreadExecutor { runnable -> Thread(runnable, "FumoKeyboardEngine") }
    private val worker: CoroutineDispatcher = workerExecutor.asCoroutineDispatcher()
    private val predictionExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread({ android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND); runnable.run() }, "FumoContextPrediction")
    }
    private val predictionWorker = predictionExecutor.asCoroutineDispatcher()
    private var predictor: NeuralPrediction? = null
    private var predictionChecked = false
    private var predictionJob: Job? = null
    private var predictionRevision = 0L
    private var predictionWords = emptyMap<String, String>()
    private var editorCompletions = emptyMap<String, CompletionInfo>()
    private var editorCompletionRevision = 0L

    private val capsWorker = Dispatchers.IO.limitedParallelism(1)
    private var capsJob: Job? = null
    private var capsRevision = 0L

    // SupervisorJob isolates siblings but does not consume uncaught launch
    // failures. Keep a final diagnostic boundary as well as operation recovery.
    private val asyncFailureHandler=kotlinx.coroutines.CoroutineExceptionHandler { _,failure ->
        if(failure is Exception) {
            org.furrysoftwarefoundation.fumokeyboard.bridge.KeyboardDiagnostics.record(this,"asynchronous keyboard operation",failure)
            android.util.Log.e("FumoInput","Unhandled asynchronous keyboard operation",failure)
        }
        else Thread.currentThread().uncaughtExceptionHandler?.uncaughtException(Thread.currentThread(),failure)
    }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate + asyncFailureHandler)
    private var editorRecoveryAttempted=false
    private fun credentialStorageUnlocked() = getSystemService(android.os.UserManager::class.java).isUserUnlocked

    private lateinit var preferences: KeyboardPreferences
    private lateinit var rustIme: RustIme
    private lateinit var engines: Map<InputLanguage, KeyboardEngine>
    private lateinit var active: KeyboardEngine
    private var settings = KeyboardSettings()
    private val keySoundHandle = lazy {
        android.os.Trace.beginSection("FumoAudioInit")
        try { KeySoundPlayer(applicationContext) } finally { android.os.Trace.endSection() }
    }
    private val keySoundPlayer get() = keySoundHandle.value
    private var language = InputLanguage.LATIN
    private var symbols = false
    private var symbolPage = SymbolPage.PRIMARY
    private var shiftMode = ShiftMode.OFF
    private var showEmoji = false
    private var lastShiftPress = 0L
    private var generation = 0L
    private var privateMode = false
    private val activeSwipeContacts = mutableSetOf<ULong>()
    private var contactsLoaded = false
    private var keyboardStartMessage = ""
    private val failedKeyboardStarts = mutableSetOf<String>()
    private var switchingLanguage = false
    private val pendingLanguageActions = OrderedEditorQueue<KeyboardEngine>()
    private val editorDispatchQueue = OrderedEditorQueue<KeyboardEngine>()
    private var editorDispatchConsumer:Job?=null
    private val profileSelection = KeyboardProfileSelection()
    private var decoderStartRevision = 0L
    private var startingProfileId: String? = null
    private var startingEditor: EditorInfo? = null
    private data class SurfaceGeometry(val token:ULong,val target:RustIme,val generation:Long)
    private var pendingSurfaceGeometry:SurfaceGeometry?=null
    private val surfaceGeometryVersions=java.util.IdentityHashMap<RustIme,ULong>()
    private val expectedSelections = EditorSelectionTracker()
    private var editorSelection = -1 to -1

    private data class SwipeDeletion(
        val mode: BackspaceSwipeMode,
        val connection: InputConnection,
        val generation: Long,
        val before: String,
        val originalStart: Int,
        val anchor: Int,
        var start: Int,
    )

    private var swipeDeletion: SwipeDeletion? = null
    private var deleteHeld = false
    private var inputView: RustKeyboardView? = null
    private val state = MutableStateFlow(KeyboardUiState(KeyboardProfile()))
    private val inlineAutofill by lazy { InlineAutofill(this) }

    private lateinit var clipboard: ClipboardManager
    private lateinit var clipboardStore: ClipboardHistory

    @Volatile
    private var recorder: org.furrysoftwarefoundation.fumokeyboard.speech.PcmRecording? = null
    private var transcription: Job? = null
    private var speechEditor: SpeechEditor? = null
    private var speechWorker: org.furrysoftwarefoundation.fumokeyboard.speech.RemoteSpeechSession? =
        null
    private val clipboardListener =
        ClipboardManager.OnPrimaryClipChangedListener { captureClipboard() }

    private fun refreshClipboard() {
        val entries = if (privateMode) emptyList() else clipboardStore.entries()
        state.update {
            it.copy(
                clipboardEntries = entries,
                clipboardHistory = entries.map { clip -> clip.text },
                clipboardEnabled = clipboardStore.enabled
            )
        }
    }

    private fun captureClipboard() {
        if (privateMode || !isInputViewShown || !clipboardStore.enabled) return
        val clip = clipboard.primaryClip ?: return
        if (clip.description.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true) return
        val text = clip.getItemAt(0).text?.toString()?.takeIf { it.isNotBlank() } ?: return
        runCatching {
            clipboardStore.capture(
                text,
                "${clip.description.timestamp}:${text.hashCode()}"
            )
        }.onSuccess { refreshClipboard() }
    }

    private fun toggleRecording() {
        if (recorder != null) {
            stopRecording(transcribe = true); return
        }
        if (transcription?.isActive == true) {
            stopRecording(); return
        }
        if (privateMode) return
        val speech = org.furrysoftwarefoundation.fumokeyboard.speech.SpeechRepository.get(this)
        val speechLanguage = when (language) {
            InputLanguage.LATIN -> uniffi.ime_core.Language.LATIN
            InputLanguage.JAPANESE -> uniffi.ime_core.Language.JAPANESE
            InputLanguage.CHINESE -> uniffi.ime_core.Language.CHINESE
            InputLanguage.KOREAN -> uniffi.ime_core.Language.KOREAN
        }
        val connection = currentInputConnection ?: return
        val expected = generation
        transcription = scope.launch {
            val model = speech.modelFor(speechLanguage)
            if (expected != generation || connection !== currentInputConnection || !isInputViewShown) return@launch
            if (model == null) {
                startActivity(
                    Intent(
                        this@FumoInputMethodService,
                        org.furrysoftwarefoundation.fumokeyboard.SpeechModelsActivity::class.java
                    ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
                return@launch
            }
            if (checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                startActivity(
                    Intent(
                        this@FumoInputMethodService,
                        RecordingPermissionActivity::class.java
                    ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
                return@launch
            }
            recordSpeech(speech, model, speechLanguage, connection)
        }
    }

    private suspend fun recordSpeech(
        speech: org.furrysoftwarefoundation.fumokeyboard.speech.SpeechRepository,
        model: uniffi.ime_speech.ModelId,
        speechLanguage: uniffi.ime_core.Language,
        connection: InputConnection,
    ) {
        val next =
            runCatching { org.furrysoftwarefoundation.fumokeyboard.speech.PcmRecording() }.getOrElse {
                state.update { it.copy(recordingMessage = getString(R.string.ui_could_not_start_microphone)) }
                return
            }
        var owner: SpeechEditor? = null
        val remote = org.furrysoftwarefoundation.fumokeyboard.speech.RemoteSpeechSession(this)
        speechWorker = remote
        try {
            generation++
            expectedSelections.clear()
            val speechContext = runCatching {
                connection.getTextBeforeCursor(4096, 0)?.toString().orEmpty()
            }.getOrDefault("")
            val currentOwner =
                SpeechEditor(connection, editorSelection.first, editorSelection.second)
            owner = currentOwner
            speechEditor = currentOwner
            recorder = next
            state.update {
                it.copy(
                    panel = KeyboardPanel.NONE, recording = true, transcribing = true,
                    recordingLevel = 0f, recordingMessage = "", candidates = emptyList(),
                    composition = org.furrysoftwarefoundation.fumokeyboard.core.Composition()
                )
            }
            remote.start(
                model, speechLanguage, speech.state.value.backend, speechContext,
                speech.state.value.precision[model] ?: uniffi.ime_speech.Precision.AUTO
            )
            kotlinx.coroutines.coroutineScope {
                launch(Dispatchers.IO) {
                    next.read { samples ->
                        ensureActive()
                        remote.append(samples)
                        val rms =
                            kotlin.math.sqrt(samples.sumOf { (it * it).toDouble() } / samples.size)
                        val level =
                            ((20 * kotlin.math.log10(rms.coerceAtLeast(0.0001)) + 60) / 50).coerceIn(
                                0.0,
                                1.0
                            ).toFloat()
                        if (recorder === next) state.update { it.copy(recordingLevel = level) }
                    }
                    remote.finishInput()
                }
                try {
                    while (speechEditor === currentOwner) {
                        val update = remote.poll()
                        if (speechEditor !== currentOwner || connection !== currentInputConnection) break
                        if (update != null) {
                            currentOwner.update(update.text, expectedSelections)
                            if (update.isFinal) break
                        }
                        delay(100)
                    }
                } finally {
                    next.stop()
                }
            }
        } catch (error: Exception) {
            if (error is kotlinx.coroutines.CancellationException && error !is kotlinx.coroutines.TimeoutCancellationException) throw error
            if (owner == null || speechEditor === owner) state.update {
                it.copy(
                    recordingMessage =
                        if (error is kotlinx.coroutines.TimeoutCancellationException) getString(R.string.ui_speech_processing_timed_out_tap_the_microphone_to_retry)
                        else error.message ?: getString(R.string.ui_transcription_failed)
                )
            }
        } finally {
            remote.close()
            if (speechWorker === remote) speechWorker = null
            runCatching { next.close() }
            if (recorder === next) recorder = null
            if (owner != null && speechEditor === owner) {
                speechEditor = null
                state.update {
                    it.copy(
                        recording = false,
                        transcribing = false,
                        recordingLevel = 0f
                    )
                }
                runCatching { owner.finish() }
                runCatching { rebaseEngine() }
            }
        }
    }

    private fun stopRecording(transcribe: Boolean = false) {
        val capture = recorder
        recorder = null
        runCatching { capture?.stop() }
        if (!transcribe) {
            val worker = speechWorker
            speechWorker = null
            worker?.close()
            val owner = speechEditor
            speechEditor = null
            val previous = transcription
            transcription = null
            previous?.cancel()
            runCatching { owner?.finish() }
            if (owner != null) runCatching { rebaseEngine() }
        }
        state.update {
            it.copy(
                recording = false, recordingLevel = 0f,
                transcribing = transcribe && it.transcribing, recordingMessage = ""
            )
        }
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        finishSwipeDeletion(commit = false)
        stopRecording()
        super.onFinishInputView(finishingInput)
    }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        updateImageSupport(info)
        refreshImages()
        state.update {
            it.copy(
                panel = KeyboardPanel.NONE,
                clipboardHistory = if (privateMode) emptyList() else clipboardStore.read(),
                recordingMessage = keyboardStartMessage
            )
        }
        captureClipboard()
        refreshClipboard()
        val clipboardUi =
            createDeviceProtectedStorageContext().getSharedPreferences("clipboard_ui", MODE_PRIVATE)
        if (clipboardUi.getBoolean("return_to_clips", false)) {
            clipboardUi.edit().remove("return_to_clips").apply()
            state.update { it.copy(panel = KeyboardPanel.CLIPBOARD) }
        }
        // The IME is direct-boot aware; personal media stays credential
        // protected and must not be opened before the user's first unlock.
        if(credentialStorageUnlocked()) {
            val mediaUi = getSharedPreferences("media_ui", MODE_PRIVATE)
            if (mediaUi.getBoolean("return_to_images", false)) {
                mediaUi.edit().remove("return_to_images").apply()
                if (supportsImages(state.value.imageMimeTypes)) state.update { it.copy(panel = KeyboardPanel.MEDIA) }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        clipboard = getSystemService(ClipboardManager::class.java)
        clipboardStore = ClipboardHistory(applicationContext.createDeviceProtectedStorageContext())
        clipboard.addPrimaryClipChangedListener(clipboardListener)
        val directBootContext = applicationContext.createDeviceProtectedStorageContext()
        preferences = KeyboardPreferences(directBootContext)
        rustIme = RustIme(directBootContext, onLanguageDataReady = { locale ->
            scope.launch {
                if (!languageDataClosed) {
                    languageDataActivation.available(LanguageData.id(locale), LanguageData.id(settings.currentKeyboard.locale))
                    activateLanguageDataIfIdle()
                } // A hidden editor waits for reopening or its next normal Start.
            }
        })
        scope.launch { state.collect { activateLanguageDataIfIdle() } }
        scope.launch {
            LanguageData.states.collect { downloads ->
                val download = downloads[LanguageData.id(settings.currentKeyboard.locale)]
                keyboardStartMessage = when {
                    download == null || download.ready -> ""
                    download.error != null -> getString(R.string.ui_download_failed_1_s, download.error)
                    else -> getString(R.string.language_data_downloading,
                        java.util.Locale.forLanguageTag(settings.currentKeyboard.locale.replace('_', '-')).getDisplayLanguage(),
                        (download.received * 100 / download.total.coerceAtLeast(1)).toInt())
                }
                state.update { current ->
                    if (current.recording || current.transcribing) current
                    else current.copy(recordingMessage = keyboardStartMessage)
                }
            }
        }
        engines = InputLanguage.entries.associateWith(rustIme::engine)
        active = engines.getValue(settings.currentKeyboard.language)
        // UniFFI's first call registers JNI/JNA methods and callbacks. Prepare
        // that boundary while Android binds the service, rather than during
        // the first visible SurfaceView constructor. This loads no models and
        // creates no EGL/Skia context.
        scope.launch(worker) {
            android.os.Trace.beginSection("FumoRenderBindings")
            try {
                android.os.Trace.beginSection("FumoRenderDlopen")
                try { System.loadLibrary("ime_render") } finally { android.os.Trace.endSection() }
                android.os.Trace.beginSection("FumoRenderRegistration")
                try { uniffi.ime_render.uniffiEnsureInitialized() } finally { android.os.Trace.endSection() }
            } catch(failure:Exception) {android.util.Log.e("FumoInput","Renderer binding preparation failed",failure)}
            catch(failure:LinkageError) {android.util.Log.e("FumoInput","Renderer library preparation failed",failure)}
            finally { android.os.Trace.endSection() }
        }
        observeSettings()
    }

    private fun observeSettings() {
        if(settingsJob?.isActive==true)return
        settingsJob=scope.launch {
            preferences.settings.onEach { value ->
                val previousKeyboard = settings.currentKeyboard.id
                // Bootstrap the framework choice once. An unchanged subtype
                // cannot override a native profile which has no Android subtype.
                val bootstrap=!profileSelection.bootstrapped
                val selectedId = profileSelection.preferences(value.currentKeyboard.id,
                    value.enabledKeyboards.map { it.id }.toSet(),
                    if(bootstrap) systemKeyboard(value)?.id else null,
                    value.lastFrameworkKeyboardId,!bootstrap||hasSystemSubtype(value.currentKeyboard.id))
                val selected=value.enabledKeyboards.find {it.id==selectedId}?:value.currentKeyboard
                settings = value.selecting(selected)
                val frameworkId=profileSelection.frameworkProfileId?:value.lastFrameworkKeyboardId
                val reconcileProfile=selected.id!=value.currentKeyboard.id
                if(reconcileProfile||frameworkId!=value.lastFrameworkKeyboardId) scope.launch {
                    preferences.update { current ->
                        val next=current.copy(lastFrameworkKeyboardId=frameworkId)
                        if(reconcileProfile) current.enabledKeyboards.find {it.id==selected.id}?.let(next::selecting)?:next else next }
                }
                // Prepare enabled sounds while preferences arrive; a silent
                // keyboard never constructs SoundPool or loads unused audio.
                if (settings.sound) keySoundPlayer.prepare(settings.keySound)
                if (!isInputViewShown) {
                    language = settings.currentKeyboard.language
                    active = engines.getValue(language)
                } else if (previousKeyboard != settings.currentKeyboard.id && !switchingLanguage) switchKeyboard(
                    settings.currentKeyboard,
                    force = true,
                    syncSystem = false
                )
                // Enabled layouts and UI preferences do not depend on decoder configuration.
                rebuildLayout()
            }.retryWhen { failure,attempt ->
                if(failure is Exception&&failure !is kotlinx.coroutines.CancellationException&&attempt<3) {
                    android.util.Log.w("FumoInput","Keyboard preferences observation failed; retrying",failure)
                    delay(250L*(attempt+1));true
                }else false
            }.collectLatest { value ->
                try {
                    val configured = withContext(worker) {
                        val update = rustIme.configure(
                            value.suggestions,
                            value.personalization,
                            value.autoCorrection,
                            lowercaseSuggestions = value.lowercaseSuggestions,
                            autoCapitalization = value.autoCapitalization,
                            nextWordSuggestions = value.nextWordSuggestions,
                            emojiSuggestions = value.emojiSuggestions,
                            doubleSpacePeriod = value.doubleSpacePeriod,
                            blockPotentiallyOffensive = value.blockPotentiallyOffensive,
                        )
                        if (value.contactSuggestions &&
                            checkSelfPermission(android.Manifest.permission.READ_CONTACTS) == PackageManager.PERMISSION_GRANTED
                        ) {
                            if (!contactsLoaded) {
                                refreshRustContacts()
                                contactsLoaded = true
                            }
                        } else if (contactsLoaded) {
                            rustIme.clearContacts()
                            contactsLoaded = false
                        }
                        update
                    }
                    inputView?.attachEngine(rustIme.sharedHandle)
                    apply(configured)
                }catch(failure:Exception) {
                    if(failure is kotlinx.coroutines.CancellationException)throw failure
                    android.util.Log.e("FumoInput","Keyboard settings configuration failed; retaining preferences subscription",failure)
                }
            }
        }
    }

    // The framework extract editor is a legacy View UI. Keep the application's
    // editor visible in landscape while the native keyboard handles input.
    override fun onEvaluateFullscreenMode(): Boolean = false

    override fun onComputeInsets(outInsets: Insets) {
        super.onComputeInsets(outInsets)
        val previewMargin = (64 * resources.displayMetrics.density).toInt()
        val overlay=inputView?.expandedOverlayInset()?:0
        val decor=window.window?.decorView
        val base=inputView?.baseKeyboardHeight()?:0
        // Keep the native bottom-anchored content inset valid during both
        // directions of a window resize, including the closing modal frame.
        if(base>0) {
            val normalVisible=(base-previewMargin).coerceAtLeast(0)
            val top=((decor?.height?:resources.displayMetrics.heightPixels)-normalVisible).coerceAtLeast(0)
            outInsets.contentTopInsets=top;outInsets.visibleTopInsets=top
        } else {outInsets.contentTopInsets+=previewMargin;outInsets.visibleTopInsets+=previewMargin}
        if(overlay>0) {
            outInsets.touchableInsets=Insets.TOUCHABLE_INSETS_REGION
            outInsets.touchableRegion.set(0,0,decor?.width?:resources.displayMetrics.widthPixels,decor?.height?:resources.displayMetrics.heightPixels)
        } else outInsets.touchableInsets=Insets.TOUCHABLE_INSETS_CONTENT
    }

    override fun onCreateInputView(): View {
        window.window?.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT))
        inputStateJob?.cancel(); inlineStateJob?.cancel(); inputView?.close()
        return RustKeyboardView(this, rustIme.availableSharedHandle(), ::onAction,
            onConfiguration = ::surfaceConfiguration,
            onEditClipboard = { id ->
                val clip = state.value.clipboardEntries.find { it.id == id }
                startActivity(Intent(this,org.furrysoftwarefoundation.fumokeyboard.ClipboardEditorActivity::class.java)
                    .putExtra("clip_id",id).putExtra("clip_text",clip?.text.orEmpty()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            },
            onPopupSelection = { if(settings.vibration) inputView?.performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS) },
            onInteractionIdle = ::activateLanguageDataIfIdle,
            canRetireSurface = {editorDispatchConsumer?.isActive!=true&&editorDispatchQueue.size==0&&pendingLanguageActions.size==0&&!switchingLanguage},
        ).also { view ->
            inputView=view
            // View creation and asynchronous preferences/configuration can run
            // in either order. Always complete the attachment for this view;
            // constructing a cold decoder stays off the main thread.
            scope.launch {
                val target=rustIme
                try {
                    val handle=withContext(worker) { target.sharedHandle }
                    if(inputView===view&&rustIme===target) view.attachEngine(handle)
                }catch(failure:Exception) {
                    if(failure is kotlinx.coroutines.CancellationException)throw failure
                    android.util.Log.e("FumoInput","Keyboard engine attachment failed",failure)
                }
            }
            inputStateJob=scope.launch { state.collect { current ->
                view.render(current,inputViewSession.toULong(),generation,currentNativePalette())
            } }
            inlineStateJob=scope.launch { inlineAutofill.views.collect { views -> view.setInlineSuggestions(inlineAutofillStrip(this@FumoInputMethodService,views)) } }
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        nativePalette=null
        if (::rustIme.isInitialized) rebuildLayout()
    }

    override fun onWindowShown() {
        super.onWindowShown()
        updateNavigationAppearance()
        observeSettings()
        inputView?.resume()
        activateLanguageDataIfIdle()
    }

    override fun onWindowHidden() {
        // The native surface survives hiding; cancel contacts and expansion.
        inputViewSession++
        inputView?.pause()
        super.onWindowHidden()
    }

    private fun sameEditor(previous:EditorInfo?,next:EditorInfo?):Boolean = previous!=null&&next!=null&&
        previous.packageName==next.packageName&&previous.fieldId==next.fieldId&&previous.fieldName==next.fieldName&&
        previous.inputType==next.inputType&&previous.imeOptions==next.imeOptions&&
        previous.privateImeOptions==next.privateImeOptions&&previous.contentMimeTypes?.toList()==next.contentMimeTypes?.toList()

    private fun surfaceConfiguration(token:ULong) {
        val update=SurfaceGeometry(token,rustIme,generation)
        if(token<=(surfaceGeometryVersions[update.target]?:0UL)) {
            uniffi.ime_render.discardNativeInput(token);return
        }
        if(update.target===rustIme&&switchingLanguage) {
            if(pendingSurfaceGeometry?.token?.let {it<token}!=false) {
                clearPendingSurfaceGeometry();pendingSurfaceGeometry=update
            }else uniffi.ime_render.discardNativeInput(token)
            return
        }
        surfaceGeometryVersions[update.target]=token
        scope.launch {withContext(worker) {
            if(update.target===rustIme&&update.generation==generation)
                runCatching {update.target.applyNativeConfiguration(token)}
            else uniffi.ime_render.discardNativeInput(token)
        } }
    }

    private fun clearPendingSurfaceGeometry() {
        pendingSurfaceGeometry?.let {uniffi.ime_render.discardNativeInput(it.token)}
        pendingSurfaceGeometry=null
    }

    private fun beginDecoderStart(profileId:String,editor:EditorInfo?,clearPending:Boolean):Long {
        // Availability already delivered before this Start will be observed by
        // the native loader. A later download callback remains pending.
        languageDataActivation.clear()
        decoderStartRevision++
        switchingLanguage=true
        startingProfileId=profileId;startingEditor=editor
        if(clearPending) {
            discardPending(pendingLanguageActions);discardPending(editorDispatchQueue)
            clearPendingSurfaceGeometry()
        }
        return decoderStartRevision
    }

    private fun finishDecoderStart(expected:Long,revision:Long) {
        if(expected!=generation||revision!=decoderStartRevision)return
        // Capture geometry synchronously: the normal callback travels through
        // the frame thread and can arrive after this start acknowledgment.
        val token=inputView?.geometryConfiguration(expected)
        if(token!=null) {
            val update=SurfaceGeometry(token,rustIme,expected)
            surfaceGeometryVersions[rustIme]=token
            if(pendingSurfaceGeometry?.token?.let {it<=token}!=false)clearPendingSurfaceGeometry()
            acknowledgeStartGeometry(expected,revision,update)
        }else releaseDecoderStart(expected,revision)
    }

    private fun acknowledgeStartGeometry(expected:Long,revision:Long,update:SurfaceGeometry) {
        scope.launch {
            withContext(worker) {
                if(expected==generation&&revision==decoderStartRevision&&update.target===rustIme)
                    runCatching {update.target.applyNativeConfiguration(update.token)}
                else uniffi.ime_render.discardNativeInput(update.token)
            }
            if(expected!=generation||revision!=decoderStartRevision)return@launch
            val next=pendingSurfaceGeometry
            if(next!=null&&next.target===rustIme&&next.generation==expected) {
                pendingSurfaceGeometry=null
                surfaceGeometryVersions[rustIme]=next.token
                acknowledgeStartGeometry(expected,revision,next)
            }else releaseDecoderStart(expected,revision)
        }
    }

    private fun releaseDecoderStart(expected:Long,revision:Long) {
        if(expected!=generation||revision!=decoderStartRevision)return
        clearPendingSurfaceGeometry()
        switchingLanguage=false
        startingProfileId=null;startingEditor=null
        while(true) {
            val pending=pendingLanguageActions.poll()?:break
            if(expected!=generation||revision!=decoderStartRevision||pending.generation!=generation||pending.engine!==active) {
                discardNativeAction(pending.action);discardPending(pendingLanguageActions);break
            }
            onAction(pending.action)
        }
        consumeEditorDispatch()
        activateLanguageDataIfIdle()
    }

    override fun onStartInput(attribute: EditorInfo?, restarting: Boolean) {
        editorCompletions = emptyMap()
        val continuingStart=restarting&&switchingLanguage&&
            startingProfileId==settings.currentKeyboard.id&&sameEditor(startingEditor,attribute)
        if(!continuingStart) {
            if(!restarting)editorRecoveryAttempted=false
            inputViewSession++
            activeSwipeContacts.clear()
            inlineAutofill.clear()
            swipeDeletion = null
            deleteHeld = false
            stopRecording()
        }
        super.onStartInput(attribute, restarting)
        updateImageSupport(attribute)
        val editor = attribute ?: return
        if(!continuingStart)editorSelection = editor.initialSelStart to editor.initialSelEnd
        // A redundant framework restart may arrive during an explicit switch.
        // Its queued native tokens still belong to this exact transaction.
        if(!continuingStart)generation++
        val startRevision=beginDecoderStart(settings.currentKeyboard.id,editor,!continuingStart)
        if(!continuingStart)expectedSelections.clear()
        symbols = false
        symbolPage = SymbolPage.PRIMARY
        lastShiftPress = 0L
        showEmoji = false
        privateMode = isPrivate(editor)
        state.update {
            it.copy(
                composition = org.furrysoftwarefoundation.fumokeyboard.core.Composition(),
                candidates = emptyList(),
                nextKeyProbabilities = emptyMap(),
                panel = KeyboardPanel.NONE,
                recordingMessage = keyboardStartMessage,
                clipboardHistory = if (privateMode) emptyList() else it.clipboardHistory,
                clipboardEntries = if (privateMode) emptyList() else it.clipboardEntries
            )
        }
        language = settings.currentKeyboard.language
        shiftMode = automaticShift(
            editor.inputType,
            language,
            cursorCapsModeNow(editor.inputType, language), settings.currentKeyboard.locale
        )
        active = engines.getValue(language)
        val engine = active
        val before = currentInputConnection?.getTextBeforeCursor(256, 0)?.toString().orEmpty()
        val after = currentInputConnection?.getTextAfterCursor(128, 0)?.toString().orEmpty()
        val session = EditorSession(
            generation, editor.inputType,
            settings.currentKeyboard.locale,
            privateMode, before, after, settings.currentKeyboard.layout
        )
        // Editor UI must change immediately, without waiting for dictionary work.
        rebuildLayout()
        val requestedProfile = settings.currentKeyboard
        scope.launch {
            try {
                val update = withContext(worker) { engine.start(session) }
                if (update.generation == generation&&startRevision==decoderStartRevision) {
                    failedKeyboardStarts.clear()
                    apply(update)
                    rebuildLayout()
                }
            } catch (failure: Exception) {
                if (failure is kotlinx.coroutines.CancellationException) throw failure
                if(startRevision==decoderStartRevision)recoverKeyboardStart(requestedProfile, session.generation, failure)
            } finally {
                finishDecoderStart(session.generation,startRevision)
            }
        }
    }

    override fun onFinishInput() {
        editorCompletions = emptyMap()
        languageDataActivation.clear()
        inputViewSession++
        activeSwipeContacts.clear()
        inlineAutofill.clear()
        finishSwipeDeletion(commit = false)
        stopRecording()
        currentInputConnection?.finishComposingText()
        generation++
        decoderStartRevision++
        startingProfileId=null;startingEditor=null
        switchingLanguage = false
        clearPendingSurfaceGeometry()
        discardPending(pendingLanguageActions);discardPending(editorDispatchQueue)
        expectedSelections.clear()
        val engine = active
        scope.launch {
            try {withContext(worker) { engine.finish() }}
            catch(failure:Exception) {
                if(failure is kotlinx.coroutines.CancellationException)throw failure
                android.util.Log.e("FumoInput","Finishing a retired editor failed",failure)
            }
        }
        state.update {
            it.copy(
                composition = org.furrysoftwarefoundation.fumokeyboard.core.Composition(),
                candidates = emptyList(),
                nextKeyProbabilities = emptyMap()
            )
        }
        super.onFinishInput()
    }

    override fun onCurrentInputMethodSubtypeChanged(newSubtype: InputMethodSubtype?) {
        super.onCurrentInputMethodSubtypeChanged(newSubtype)
        // Switching back to an IME without choosing a subtype must retain its
        // saved profile, rather than Android's implicitly computed first subtype.
        if (android.provider.Settings.Secure.getInt(
                contentResolver,
                android.provider.Settings.Secure.SELECTED_INPUT_METHOD_SUBTYPE, -1
            ) == -1
        ) return
        val profileId = newSubtype?.getExtraValueOf("ProfileId") ?: return
        val selected=profileSelection.frameworkChanged(profileId,settings.enabledKeyboards.map {it.id}.toSet())?:return
        // The acknowledgment can arrive after the profile itself was saved.
        // Persist its identity even when switchKeyboard is already a no-op.
        scope.launch {preferences.update {it.copy(lastFrameworkKeyboardId=selected)}}
        settings.enabledKeyboards.firstOrNull { it.id == selected }
            ?.let { switchKeyboard(it, syncSystem = false) }
    }

    override fun onCreateInlineSuggestionsRequest(uiExtras: android.os.Bundle) =
        inlineAutofill.request(uiExtras, state.value.darkTheme)

    override fun onInlineSuggestionsResponse(response: android.view.inputmethod.InlineSuggestionsResponse) =
        inlineAutofill.accept(response)

    override fun onUpdateSelection(
        oldSelStart: Int,
        oldSelEnd: Int,
        newSelStart: Int,
        newSelEnd: Int,
        candidatesStart: Int,
        candidatesEnd: Int
    ) {
        super.onUpdateSelection(
            oldSelStart,
            oldSelEnd,
            newSelStart,
            newSelEnd,
            candidatesStart,
            candidatesEnd
        )
        editorSelection = newSelStart to newSelEnd
        if (expectedSelections.acknowledge(newSelStart, newSelEnd)) return
        speechEditor?.let { owner ->
            if (owner.ownsSelection(newSelStart, newSelEnd)) return
            stopRecording()
            return
        }
        refreshAutomaticShift()
        if (oldSelStart == newSelStart && oldSelEnd == newSelEnd) return
        expectedSelections.clear()
        // An editor/user cursor change ends the gesture without touching the new selection.
        if (swipeDeletion != null) {
            swipeDeletion = null; rebaseEngine(); return
        }
        if (newSelStart != newSelEnd) {
            rebaseEngine(); return
        }
        inputViewSession++
        activeSwipeContacts.clear()
        // This is a notification of a move the editor already performed, not
        // a cursor command. Rebase all languages without moving it a second time.
        val expected = generation
        val before = currentInputConnection?.getTextBeforeCursor(256, 0)?.toString().orEmpty()
        val after = currentInputConnection?.getTextAfterCursor(128, 0)?.toString().orEmpty()
        val engine = active
        scope.launch {
            try {
                val update = withContext(worker) { engine.selectionChanged(before, after) }
                if (expected == generation) apply(update)
            }catch(failure:Exception) {
                if(failure is kotlinx.coroutines.CancellationException)throw failure
                recoverEditorOperation("selection change",expected,failure)
            }
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK &&
            (nativeModalBackDown || inputView?.dismissNativeModal() == true)) {
            nativeModalBackDown = true
            return true
        }
        val action = when (keyCode) {
            KeyEvent.KEYCODE_DEL -> KeyAction.Delete
            KeyEvent.KEYCODE_ENTER -> KeyAction.Enter
            KeyEvent.KEYCODE_SPACE -> KeyAction.Space
            else -> event.unicodeChar.takeIf { it > 0 }
                ?.let { KeyAction.Text(String(Character.toChars(it))) }
        } ?: return super.onKeyDown(keyCode, event)
        if (inputView?.localInput(action) != true) onAction(action)
        return true
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK && nativeModalBackDown) {
            nativeModalBackDown = false
            return true
        }
        return super.onKeyUp(keyCode, event)
    }

    /** Rebase the engine after an editor-side replacement; stale composing text must not return. */
    private fun rebaseEngine(preserveExpectedSelections: Boolean = false, recoverFailure:Boolean = true) {
        val editor = currentInputEditorInfo ?: return
        val connection = currentInputConnection ?: return
        generation++
        var setupRevision:Long?=null
        try {
            val startRevision=beginDecoderStart(settings.currentKeyboard.id,editor,true)
            setupRevision=startRevision
            if (!preserveExpectedSelections) expectedSelections.clear()
            val expected = generation
            val engine = active
            val session = EditorSession(
                expected, editor.inputType,
                settings.currentKeyboard.locale, privateMode,
                connection.getTextBeforeCursor(256, 0)?.toString().orEmpty(),
                connection.getTextAfterCursor(128, 0)?.toString().orEmpty(), settings.currentKeyboard.layout
            )
            state.update {
                it.copy(
                    composition = org.furrysoftwarefoundation.fumokeyboard.core.Composition(),
                    candidates = emptyList(),
                    nextKeyProbabilities = emptyMap()
                )
            }
            rebuildLayout()
            val requestedProfile = settings.currentKeyboard
            scope.launch {
                try {
                    val update = withContext(worker) { engine.start(session) }
                    if (expected == generation&&startRevision==decoderStartRevision) { failedKeyboardStarts.clear(); apply(update) }
                } catch (failure: Exception) {
                    if (failure is kotlinx.coroutines.CancellationException) throw failure
                    if(startRevision==decoderStartRevision) {
                        if(recoverFailure)recoverKeyboardStart(requestedProfile, expected, failure)
                        else {
                            android.util.Log.e("FumoInput","Editor recovery could not start",failure)
                            state.update {it.copy(recordingMessage=getString(R.string.ui_this_keyboard_could_not_start_choose_another_keyboard_in_settings))}
                        }
                    }
                } finally {
                    finishDecoderStart(expected,startRevision)
                }
            }
        }catch(failure:Exception) {
            if(failure is kotlinx.coroutines.CancellationException)throw failure
            android.util.Log.e("FumoInput","Editor rebase setup failed",failure)
            if(setupRevision==null||setupRevision==decoderStartRevision) {
                switchingLanguage=false;startingProfileId=null;startingEditor=null
                runCatching {clearPendingSurfaceGeometry();discardPending(pendingLanguageActions);discardPending(editorDispatchQueue)}
                state.update {it.copy(recordingMessage=getString(R.string.ui_this_keyboard_could_not_start_choose_another_keyboard_in_settings))}
            }
        }
    }

    private fun onAction(action: KeyAction) {
        val completion = (action as? KeyAction.SelectCandidate)?.let { editorCompletions[it.id] }
        if (action is KeyAction.SelectCandidate && action.id.startsWith("editor:") && completion == null) return
        if (completion != null) {
            editorCompletions = emptyMap()
            currentInputConnection?.let { connection ->
                connection.finishComposingText()
                connection.commitCompletion(completion)
                rebaseEngine()
            }
            return
        }
        editorCompletions = emptyMap()
        if(action !is KeyAction.NativeInput||action.contacts.isEmpty()||action.contacts.any {!it.sliding||it.finished}) {
            editorDispatchQueue.fence();pendingLanguageActions.fence()
        }
        val predicted = (action as? KeyAction.SelectCandidate)?.let { predictionWords[it.id] }
        predictionRevision++
        predictionJob?.cancel()
        predictionWords = emptyMap()
        inputView?.setContextPredictions(generation,emptyList())
        if (predicted != null && state.value.composition.text.isEmpty() && !privateMode) {
            currentInputConnection?.let { connection ->
                connection.beginBatchEdit()
                try {
                    val latin = language == InputLanguage.LATIN
                    val before = if (latin) connection.getTextBeforeCursor(1, 0)?.lastOrNull() else null
                    val separator = if (before != null && (before.isLetterOrDigit() || before in ".,!?;:)]}")) " " else ""
                    connection.commitText(separator + predicted + if (latin) " " else "", 1)
                    connection.finishComposingText()
                } finally { connection.endBatchEdit() }
                rebaseEngine()
            }
            return
        }

        // The new layout can appear before its dictionary is ready. Preserve
        // input during that transition instead of silently discarding taps.
        if (switchingLanguage && action !is KeyAction.SelectKeyboard) {
            pendingLanguageActions.offer(action,generation,active,rustIme)?.let {discardNativeAction(it.action)}
            return
        }
        if (action is KeyAction.SelectCandidate) {
            // Suggestions can be selected while another finger remains on the grid.
            inputViewSession++
            activeSwipeContacts.clear()
        }
        when (action) {
            is KeyAction.Swipe -> action.strokes.forEach {
                if (it.finished) activeSwipeContacts.remove(
                    it.id
                ) else activeSwipeContacts.add(it.id)
            }

            is KeyAction.NativeInput -> action.contacts.forEach { if(it.finished) activeSwipeContacts.remove(it.id) else activeSwipeContacts.add(it.id) }
            is KeyAction.CancelSwipe -> activeSwipeContacts.remove(action.id)
            else -> Unit
        }
        if (speechEditor != null && action != KeyAction.ToggleRecording && action !is KeyAction.DeleteHeld) {
            stopRecording()
        }
        if (action is KeyAction.DeleteHeld) {
            deleteHeld = action.held
            if (!deleteHeld) refreshAutomaticShift()
            return
        }
        when (action) {
            is KeyAction.PreviewSwipeDeletion -> {
                previewSwipeDeletion(action.units)
                return
            }

            KeyAction.CommitSwipeDeletion -> {
                finishSwipeDeletion(commit = true); return
            }

            KeyAction.CancelSwipeDeletion -> {
                finishSwipeDeletion(commit = false); return
            }

            else -> finishSwipeDeletion(commit = false)
        }
        if (action !is KeyAction.CancelSwipe && (action !is KeyAction.Swipe || action.strokes.any { it.finished })) feedback()
        if (!state.value.recording && (action is KeyAction.Text || action == KeyAction.Space || action == KeyAction.Delete)) state.update {
            it.copy(
                recordingMessage = ""
            )
        }
        if (action == KeyAction.Delete && !currentInputConnection?.getSelectedText(0)
                .isNullOrEmpty()
        ) {
            currentInputConnection?.finishComposingText()
            currentInputConnection?.commitText("", 1)
            rebaseEngine()
            return
        }
        when (action) {
            KeyAction.DocumentSave, KeyAction.DocumentCancel -> Unit
            KeyAction.Shift -> toggleShift()
            KeyAction.CapsLock -> {
                shiftMode = if(shiftMode==ShiftMode.CAPS_LOCK) ShiftMode.OFF else ShiftMode.CAPS_LOCK
                lastShiftPress=0L;rebuildLayout()
            }
            KeyAction.Tab -> {
                currentInputConnection?.finishComposingText()
                sendDownUpKeyEvents(KeyEvent.KEYCODE_TAB);rebaseEngine()
            }
            KeyAction.ShowKeys -> {
                symbols=false;showEmoji=false;symbolPage=SymbolPage.PRIMARY
                state.update { it.copy(panel=KeyboardPanel.NONE,showEmoji=false) };rebuildLayout()
            }
            is KeyAction.SelectSymbolPage -> {
                symbols = true
                symbolPage = action.page
                showEmoji = false
                rebuildLayout()
            }

            KeyAction.Symbols -> {
                symbols = !symbols; symbolPage = SymbolPage.PRIMARY; showEmoji =
                    false; rebuildLayout()
            }

            KeyAction.Emoji -> {
                showEmoji = !showEmoji
                state.update { it.copy(panel = KeyboardPanel.NONE) }
                rebuildLayout()
            }

            KeyAction.ShowLanguagePicker -> showLanguagePicker()
            is KeyAction.SelectKeyboard -> settings.enabledKeyboards.find { it.id == action.id }
                ?.let { switchKeyboard(it) }

            KeyAction.NextLanguage -> {
                val keyboards = settings.enabledKeyboards
                switchKeyboard(keyboards[(keyboards.indexOf(settings.currentKeyboard) + 1) % keyboards.size])
            }

            KeyAction.Settings -> {
                requestHideSelf(0)
                startActivity(
                    Intent(this, MainActivity::class.java)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                )
            }

            KeyAction.OpenBitwarden -> {
                val intent = packageManager.getLaunchIntentForPackage("com.x8bit.bitwarden")
                if (intent == null) {
                    android.widget.Toast.makeText(
                        this,
                        getString(R.string.ui_bitwarden_is_not_installed),
                        android.widget.Toast.LENGTH_SHORT
                    ).show()
                } else try {
                    startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                } catch (_: android.content.ActivityNotFoundException) {
                    android.widget.Toast.makeText(
                        this,
                        getString(R.string.ui_bitwarden_is_unavailable),
                        android.widget.Toast.LENGTH_SHORT
                    ).show()
                }
            }

            is KeyAction.PasteClipboard -> {
                if (privateMode) return
                currentInputConnection?.finishComposingText()
                currentInputConnection?.commitText(action.text, 1)
                rebaseEngine()
            }

            KeyAction.ToggleRecording -> toggleRecording()
            KeyAction.ToggleToolbarMenu -> state.update { it.copy(panel = if (it.panel == KeyboardPanel.MENU) KeyboardPanel.NONE else KeyboardPanel.MENU) }
            KeyAction.ResizeKeyboard -> state.update { it.copy(panel = KeyboardPanel.RESIZE) }
            is KeyAction.SetKeyboardHeight -> {
                val height = action.scale.coerceIn(.75f, 1.4f)
                scope.launch { preferences.update { it.copy(heightScale = height, heightRevision = action.revision.toLong()) } }
            }
            is KeyAction.SetOneHandedMode -> {
                settings = settings.copy(oneHandedMode = action.mode)
                rebuildLayout()
                scope.launch { preferences.update { it.copy(oneHandedMode = action.mode) } }
            }

            KeyAction.ToggleClipboard -> {
                captureClipboard()
                refreshClipboard()
                state.update { it.copy(panel = if (it.panel == KeyboardPanel.CLIPBOARD) KeyboardPanel.NONE else KeyboardPanel.CLIPBOARD) }
            }

            KeyAction.ToggleMedia -> {
                if (state.value.panel == KeyboardPanel.MEDIA) state.update { it.copy(panel = KeyboardPanel.NONE) }
                else if (supportsImages(state.value.imageMimeTypes)) {
                    showEmoji = false
                    state.update {
                        it.copy(
                            panel = KeyboardPanel.MEDIA,
                            showEmoji = false,
                            mediaMessage = ""
                        )
                    }
                    refreshImages()
                }
            }

            is KeyAction.MoveTextCursor -> moveTextCursor(action.delta)
            KeyAction.ImportImages -> startActivity(
                Intent(
                    this,
                    StickerLibraryActivity::class.java
                ).putExtra("from_keyboard", true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )

            is KeyAction.RemoveImage -> scope.launch {
                val result = runCatching {
                    withContext(Dispatchers.IO) {
                        ImageLibrary(this@FumoInputMethodService).remove(action.id)
                    }
                }
                if (result.isFailure) state.update { it.copy(mediaMessage = result.exceptionOrNull()?.message.orEmpty()) }
                refreshImages()
            }

            is KeyAction.SendImage -> sendImage(action.id)
            KeyAction.ToggleClipboardEnabled -> {
                clipboardStore.setEnabled(!clipboardStore.enabled); captureClipboard(); refreshClipboard()
            }

            is KeyAction.PinClipboard -> {
                clipboardStore.pin(action.ids, action.pinned); refreshClipboard()
            }

            is KeyAction.RemoveClipboard -> {
                clipboardStore.remove(action.ids); refreshClipboard()
            }

            is KeyAction.SaveClipboard -> {
                clipboardStore.edit(action.id, action.text); refreshClipboard()
            }

            KeyAction.ClearClipboard -> {
                clipboardStore.save(emptyList()); refreshClipboard()
            }

            is KeyAction.DeleteClipboard -> {
                val entries = clipboardStore.read().filterNot { it == action.text }
                clipboardStore.save(entries); refreshClipboard()
            }

            else -> {
                dispatch(action)
                if ((action is KeyAction.Text && action.text.any(Char::isLetter)) ||
                    (action is KeyAction.Swipe && action.strokes.all { it.finished }) ||
                    (action is KeyAction.NativeInput && action.contacts.isNotEmpty() && action.contacts.all { it.finished })
                ) {
                    lastShiftPress = 0L
                    if (shiftMode == ShiftMode.ONE_SHOT) {
                        shiftMode = ShiftMode.OFF; rebuildLayout()
                    }
                }
            }
        }
    }

    /** Space scrubbing always moves in the document, independently of conversion clauses. */
    private fun moveTextCursor(delta: Int) {
        val connection = currentInputConnection ?: return
        val extracted =
            connection.getExtractedText(android.view.inputmethod.ExtractedTextRequest(), 0)
                ?: return
        val text = extracted.text.toString()
        val boundaries =
            android.icu.text.BreakIterator.getCharacterInstance().apply { setText(text) }
        var cursor = extracted.selectionEnd.coerceIn(0, text.length)
        repeat(kotlin.math.abs(delta).coerceAtMost(text.length)) {
            val next = if (delta < 0) boundaries.preceding(cursor) else boundaries.following(cursor)
            if (next != android.icu.text.BreakIterator.DONE) cursor = next
        }
        connection.finishComposingText()
        val absolute = extracted.startOffset + cursor
        expectedSelections.record(absolute, absolute)
        connection.setSelection(absolute, absolute)
        // The editor acknowledges our move asynchronously. Keep that expectation
        // across the decoder rebase, otherwise onUpdateSelection resets the held
        // space gesture as if the user had moved the cursor outside the keyboard.
        rebaseEngine(preserveExpectedSelections = true)
    }

    private fun dispatch(action: KeyAction) {
        invalidateCapsRefresh()
        editorDispatchQueue.offer(action,generation,active,rustIme)?.let {discardNativeAction(it.action)}
        consumeEditorDispatch()
    }

    private fun discardNativeAction(action:KeyAction) {
        if(action is KeyAction.NativeInput)uniffi.ime_render.discardNativeInput(action.token)
    }

    private fun discardPending(queue:OrderedEditorQueue<KeyboardEngine>) {
        queue.drain().forEach {discardNativeAction(it.action)}
    }

    private fun recoverEditorOperation(phase:String,expected:Long,failure:Exception) {
        org.furrysoftwarefoundation.fumokeyboard.bridge.KeyboardDiagnostics.record(this,phase,failure)
        android.util.Log.e("FumoInput","Keyboard editor operation failed: $phase",failure)
        if(expected!=generation)return
        inputViewSession++;activeSwipeContacts.clear();swipeDeletion=null;deleteHeld=false
        clearPendingSurfaceGeometry();discardPending(pendingLanguageActions);discardPending(editorDispatchQueue)
        expectedSelections.clear()
        // Rebase against what the host actually contains. Never replay an edit:
        // the operation may already have reached InputConnection before failing.
        if(!editorRecoveryAttempted&&currentInputConnection!=null) {
            editorRecoveryAttempted=true
            runCatching {currentInputConnection?.finishComposingText()}
            rebaseEngine(recoverFailure=false)
        }else {
            state.update {it.copy(composition=org.furrysoftwarefoundation.fumokeyboard.core.Composition(),candidates=emptyList(),
                recordingMessage=getString(R.string.ui_this_keyboard_could_not_start_choose_another_keyboard_in_settings))}
        }
    }

    private fun consumeEditorDispatch() {
        if(switchingLanguage||editorDispatchConsumer?.isActive==true)return
        editorDispatchConsumer=scope.launch {
            try {
                while(!switchingLanguage) {
                    val pending=editorDispatchQueue.poll()?:break
                    val expected=pending.generation
                    if(expected!=generation||pending.engine!==active||pending.namespace!==rustIme) {
                        discardNativeAction(pending.action);continue
                    }
                    try {
                        val update=withContext(worker) {
                            android.os.Trace.beginSection("FumoEngineProcess")
                            try {
                                if(expected==generation&&pending.engine===active)pending.engine.process(pending.action)
                                else {discardNativeAction(pending.action);null}
                            }finally{android.os.Trace.endSection()}
                        }
                        if(update!=null&&update.generation==expected&&expected==generation&&pending.engine===active)apply(update)
                    }catch(failure:Exception) {
                        if(failure is kotlinx.coroutines.CancellationException)throw failure
                        discardNativeAction(pending.action)
                        recoverEditorOperation("input dispatch",expected,failure);break
                    }
                }
            }finally{editorDispatchConsumer=null;inputView?.releaseRetiredSurfaces();activateLanguageDataIfIdle()}
        }
    }

    /** Rust chooses character/word boundaries; Android owns editor selection and UTF-16 offsets. */
    private fun previewSwipeDeletion(units: Int) {
        var gesture = swipeDeletion
        if (gesture == null) {
            val connection = currentInputConnection ?: return
            val text = connection.getExtractedText(
                android.view.inputmethod.ExtractedTextRequest().apply { hintMaxChars = 4096 }, 0
            ) ?: return
            val end = maxOf(text.selectionStart, text.selectionEnd)
            val start = minOf(text.selectionStart, text.selectionEnd)
            if (start < 0 || end > text.text.length) return
            generation++ // Reject queued decoder updates while the gesture owns the selection.
            expectedSelections.clear()
            gesture = SwipeDeletion(
                settings.backspaceSwipeMode,
                connection,
                generation,
                text.text.subSequence(0, end).toString(),
                text.startOffset + start,
                text.startOffset + end,
                text.startOffset + start
            )
            swipeDeletion = gesture
            expectedSelections.record(
                text.startOffset + text.selectionStart,
                text.startOffset + text.selectionEnd
            )
            connection.finishComposingText()
            state.update {
                it.copy(
                    composition = org.furrysoftwarefoundation.fumokeyboard.core.Composition(),
                    candidates = emptyList(),
                    nextKeyProbabilities = emptyMap()
                )
            }
        }
        if (gesture.generation != generation || gesture.connection !== currentInputConnection) {
            swipeDeletion = null; return
        }
        val amount = units.coerceAtLeast(0).toUInt()
        val count = when (gesture.mode) {
            BackspaceSwipeMode.CHARACTERS -> characterDeletionCount(gesture.before, amount)
            BackspaceSwipeMode.WORDS -> wordDeletionCount(gesture.before, amount)
        }.toInt()
        val index = gesture.before.offsetByCodePoints(gesture.before.length, -count)
        val start = gesture.anchor - (gesture.before.length - index)
        expectedSelections.record(start, gesture.anchor)
        if (gesture.connection.setSelection(start, gesture.anchor)) gesture.start = start
        else {
            swipeDeletion = null; rebaseEngine()
        }
    }

    private fun finishSwipeDeletion(commit: Boolean) {
        val gesture = swipeDeletion ?: return
        swipeDeletion = null
        if (gesture.generation != generation || gesture.connection !== currentInputConnection) return
        val connection = gesture.connection
        val text = connection.getExtractedText(android.view.inputmethod.ExtractedTextRequest(), 0)
        val unchanged = text != null && text.startOffset + text.selectionStart == gesture.start &&
                text.startOffset + text.selectionEnd == gesture.anchor &&
                connection.getSelectedText(0)?.toString().orEmpty() == gesture.before.takeLast(
            gesture.anchor - gesture.start
        )
        if (unchanged) {
            if (commit && gesture.start < gesture.anchor) connection.commitText("", 1)
            else connection.setSelection(gesture.originalStart, gesture.anchor)
        }
        rebaseEngine()
    }

    private fun showLanguagePicker() { inputView?.showLanguagePicker() }

    private fun systemKeyboard(value: KeyboardSettings): EnabledKeyboard? {
        val selected = android.provider.Settings.Secure.getInt(
            contentResolver,
            android.provider.Settings.Secure.SELECTED_INPUT_METHOD_SUBTYPE, -1
        )
        if (selected == -1) return null
        val method =
            getSystemService(InputMethodManager::class.java).inputMethodList.firstOrNull { it.packageName == packageName }
                ?: return null
        val id = (0 until method.subtypeCount).map(method::getSubtypeAt)
            .firstOrNull { it.hashCode() == selected }?.getExtraValueOf("ProfileId")
        return value.enabledKeyboards.firstOrNull { it.id == id }
    }

    private fun hasSystemSubtype(profileId:String):Boolean {
        val method=getSystemService(InputMethodManager::class.java).inputMethodList
            .firstOrNull {it.packageName==packageName}?:return false
        return (0 until method.subtypeCount).any {method.getSubtypeAt(it).getExtraValueOf("ProfileId")==profileId}
    }

    private fun recoverKeyboardStart(profile: EnabledKeyboard, expected: Long, failure: Exception,
        preferred: EnabledKeyboard? = null, allowRecovery: Boolean = true) {
        if (expected != generation) return
        android.util.Log.w("FumoInput", "Keyboard profile could not start: ${profile.id}", failure)
        failedKeyboardStarts += profile.id
        val message = if (profile.layout == "q9")
            getString(R.string.ui_import_a_q9_code_table_in_settings_dictionary_before_using_q9)
        else getString(R.string.ui_this_keyboard_could_not_start_choose_another_keyboard_in_settings)
        val fallback = (listOfNotNull(preferred) + settings.enabledKeyboards + EnabledKeyboard.defaults.first())
            .firstOrNull { it.layout != "q9" && it.id !in failedKeyboardStarts }
        if (allowRecovery && fallback != null) {
            if (fallback !in settings.enabledKeyboards) settings = settings.copy(enabledKeyboards = settings.enabledKeyboards + fallback)
            switchKeyboard(fallback, force = true, startupMessage = message)
        } else {
            keyboardStartMessage = message
            switchingLanguage = false
            discardPending(pendingLanguageActions);discardPending(editorDispatchQueue)
            state.update { it.copy(recordingMessage = message) }
        }
    }

    private fun switchKeyboard(
        profile: EnabledKeyboard,
        force: Boolean = false,
        syncSystem: Boolean = true,
        startupMessage: String? = null
    ) {
        keyboardStartMessage = startupMessage.orEmpty()
        state.update { it.copy(panel = KeyboardPanel.NONE, recordingMessage = keyboardStartMessage) }
        profileSelection.requested(profile.id)
        if (!force && profile.id == settings.currentKeyboard.id) return
        val outgoing = active
        val outgoingProfile = settings.currentKeyboard
        // Publish the selection before any suspending engine work. A framework
        // restart must start the selected language, and a newer picker request
        // must supersede this one rather than be discarded by a busy flag.
        settings = settings.selecting(profile)
        language = profile.language
        active = engines.getValue(language)
        symbols = false
        symbolPage = SymbolPage.PRIMARY
        showEmoji = false
        val editor = currentInputEditorInfo
        shiftMode = automaticShift(
            editor?.inputType ?: 0, language,
            cursorCapsModeNow(editor?.inputType ?: 0, language), settings.currentKeyboard.locale
        )
        lastShiftPress = 0L
        generation++
        val expected = generation
        val startRevision=beginDecoderStart(profile.id,editor,true)
        val incoming = active
        rebuildLayout()
        val frameworkAtRequest=profileSelection.frameworkProfileId
        scope.launch { preferences.update {
            val enabled = if (profile in it.enabledKeyboards) it.enabledKeyboards else it.enabledKeyboards + profile
            it.copy(enabledKeyboards = enabled,lastFrameworkKeyboardId=frameworkAtRequest?:it.lastFrameworkKeyboardId).selecting(profile)
        } }
        scope.launch {
            try {
                val finish = withContext(worker) { outgoing.finish() }
                if (expected != generation||startRevision!=decoderStartRevision) return@launch
                apply(finish.copy(generation = expected))
                if (editor == null) return@launch
                val session = EditorSession(
                    expected, editor.inputType,
                    profile.locale, privateMode,
                    currentInputConnection?.getTextBeforeCursor(256, 0)?.toString().orEmpty(),
                    currentInputConnection?.getTextAfterCursor(128, 0)?.toString().orEmpty(), profile.layout
                )
                val start = withContext(worker) { incoming.start(session) }
                if (expected == generation&&startRevision==decoderStartRevision) { failedKeyboardStarts.clear(); apply(start) }
            } catch (failure: Exception) {
                if (failure is kotlinx.coroutines.CancellationException) throw failure
                if(startRevision==decoderStartRevision)recoverKeyboardStart(profile, expected, failure, outgoingProfile, startupMessage == null)
            } finally {
                finishDecoderStart(expected,startRevision)
            }
        }
        if (syncSystem) {
            val manager = getSystemService(InputMethodManager::class.java)
            val method = manager.inputMethodList.firstOrNull { it.packageName == packageName }
            if (method != null && manager.currentInputMethodSubtype?.getExtraValueOf("ProfileId") != profile.id) {
                (0 until method.subtypeCount).map(method::getSubtypeAt)
                    .firstOrNull { it.getExtraValueOf("ProfileId") == profile.id }
                    ?.let { switchInputMethod(method.id, it) }
            }
        }
    }

    private fun toggleShift() {
        invalidateCapsRefresh()
        val now = SystemClock.uptimeMillis()
        shiftMode = when (shiftMode) {
            ShiftMode.OFF -> ShiftMode.ONE_SHOT
            ShiftMode.ONE_SHOT -> if (lastShiftPress != 0L && now - lastShiftPress < 400) ShiftMode.CAPS_LOCK else ShiftMode.OFF
            ShiftMode.CAPS_LOCK -> ShiftMode.OFF
        }
        lastShiftPress = if (shiftMode == ShiftMode.ONE_SHOT) now else 0L
        rebuildLayout()
    }

    private fun invalidateCapsRefresh() {
        capsRevision++
        capsJob?.cancel()
        capsJob = null
    }

    private fun requestedCaps(inputType: Int, language: InputLanguage): Int {
        val requested = automaticCapsRequest(inputType, language, settings.currentKeyboard.locale)
        // Keep explicit all-caps fields usable when sentence capitalization is disabled.
        return if (settings.autoCapitalization) requested else requested and InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS
    }

    private fun cursorCapsModeNow(inputType: Int, language: InputLanguage): Int {
        val requested = requestedCaps(inputType, language)
        return when {
            requested == 0 -> 0
            requested and InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS != 0 -> requested
            else -> currentInputConnection?.getCursorCapsMode(requested) ?: 0
        }
    }

    private fun applyAutomaticShift(inputType: Int, language: InputLanguage, caps: Int) {
        val next = automaticShift(inputType, language, caps, settings.currentKeyboard.locale)
        if (next != shiftMode) { shiftMode = next; rebuildLayout() }
    }

    private fun refreshAutomaticShift() {
        invalidateCapsRefresh()
        // Keep manual Shift and active gestures authoritative.
        if (deleteHeld || activeSwipeContacts.isNotEmpty()) return
        if (shiftMode == ShiftMode.CAPS_LOCK || lastShiftPress != 0L) return
        val editor = currentInputEditorInfo ?: return
        val requested = requestedCaps(editor.inputType, language)
        if (requested == 0 || requested and InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS != 0) {
            applyAutomaticShift(editor.inputType, language, requested)
            return
        }
        val connection = currentInputConnection ?: return
        val expected = generation
        val revision = capsRevision
        val requestedLanguage = language
        // A slow host query must not block pointer handling, rendering or the
        // serialized engine. The single IO lane also bounds abandoned calls.
        capsJob = scope.launch {
            val caps = withContext(capsWorker) {
                ensureActive()
                runCatching { connection.getCursorCapsMode(requested) }.getOrDefault(0)
            }
            if (expected == generation && revision == capsRevision &&
                currentInputConnection === connection && isInputViewShown && !deleteHeld &&
                activeSwipeContacts.isEmpty() && lastShiftPress == 0L && shiftMode != ShiftMode.CAPS_LOCK) {
                applyAutomaticShift(editor.inputType, requestedLanguage, caps)
            }
        }
    }

    private fun updateImageSupport(editor: EditorInfo?) {
        val types = if(credentialStorageUnlocked())editor?.let { EditorInfoCompat.getContentMimeTypes(it).toList() }.orEmpty() else emptyList()
        state.update {
            it.copy(
                imageMimeTypes = types,
                mediaMessage = "",
                panel = if (it.panel == KeyboardPanel.MEDIA && !supportsImages(types)) KeyboardPanel.NONE else it.panel
            )
        }
    }

    private fun refreshImages() {
        if(!credentialStorageUnlocked()){state.update {it.copy(images=emptyList())};return}
        scope.launch {
            try {
                val images=withContext(Dispatchers.IO) { ImageLibrary(this@FumoInputMethodService).entries() }
                state.update { it.copy(images = images) }
            }catch(failure:Exception) {
                if(failure is kotlinx.coroutines.CancellationException)throw failure
                android.util.Log.w("FumoInput","Personal media unavailable",failure)
                state.update {it.copy(images=emptyList())}
            }
        }
    }

    private fun sendImage(id: String) {
        val image = state.value.images.find { it.id == id } ?: return
        val editor = currentInputEditorInfo ?: return
        val connection = currentInputConnection ?: return
        if (!acceptsImage(
                EditorInfoCompat.getContentMimeTypes(editor).toList(),
                image.mimeType
            )
        ) return
        val expected = generation
        val engine = active
        scope.launch {
            val update = withContext(worker) { engine.finish() }
            if (expected != generation) return@launch
            apply(update)
            connection.finishComposingText()
            val accepted = runCatching {
                val uri = ImageLibrary(this@FumoInputMethodService).contentUri(image)
                InputConnectionCompat.commitContent(
                    connection, editor, InputContentInfoCompat(
                        uri,
                        android.content.ClipDescription(getString(R.string.ui_fumo_image), arrayOf(image.mimeType)), null
                    ),
                    InputConnectionCompat.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null
                )
            }.getOrDefault(false)
            state.update { it.copy(mediaMessage = if (accepted) "" else getString(R.string.ui_this_app_did_not_accept_the_image)) }
        }
    }

    private fun rebuildLayout() {
        val editor = currentInputEditorInfo
        val profile = keyboardForEditor(settings.currentKeyboard, editor?.inputType ?: 0)
        val enterAction =
            editorEnterAction(editor?.imeOptions ?: 0, editor?.actionLabel, editor?.actionId ?: 0)
        val letterCase = if (shiftMode == ShiftMode.OFF) LetterCase.LOWER else LetterCase.UPPER
        val baseLayout = when {
            editor != null && editor.inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_NUMBER -> KeyboardProfile.numeric(
                false
            )

            editor != null && editor.inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_DATETIME -> KeyboardProfile.numeric(
                false
            ).copy(editorMode = "datetime")

            editor != null && editor.inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_PHONE -> KeyboardProfile.numeric(
                true
            )

            symbols -> KeyboardProfile.symbols(profile.locale, symbolPage)
            else -> KeyboardProfile.alphabet(
                profile.locale, profile.layout, letterCase,
                editorLayoutMode(editor?.inputType ?: 0)
            )
        }
        val layout = baseLayout
        state.update { old ->
            old.copy(
                profile = layout,
                activeKeyboardId = settings.currentKeyboard.id,
                language = profile.language,
                shiftMode = shiftMode,
                languages = settings.enabledKeyboards.map { profile ->
                    val locale = java.util.Locale.forLanguageTag(profile.locale.replace('_', '-'))
                    KeyboardChoice(
                        profile.id,
                        locale.getDisplayLanguage(locale),
                        profile.layoutName
                    )
                },
                darkTheme = if (settings.followSystemTheme) resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES else settings.darkTheme,
                showEmoji = showEmoji,
                keyPreview = settings.keyPreview,
                keyboardKeys = settings.keyboardKeys,
                personalizedEmoji = settings.personalization && !privateMode,
                heightScale = settings.heightScale,
                heightRevision = settings.heightRevision.toULong(),
                keyEffectStyle = settings.keyEffectStyle,
                swipeTyping = settings.swipeTyping,
                swipeTrailStyle = settings.swipeTrailStyle,
                swipeTrailColor = settings.swipeTrailColor,
                swipeTrailThickness = settings.swipeTrailThickness,
                swipeTrailTaper = settings.swipeTrailTaper,
                swipeTrailHead = settings.swipeTrailHead,
                swipeTrailGlow = settings.swipeTrailGlow,
                showHitTestBorders = settings.showHitTestBorders,
                enterKey = enterAction.key,
                actionLabel = enterAction.label,
                split = settings.splitLandscape && resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE,
                tabletLayoutMode = settings.tabletLayoutMode,
                oneHandedMode = settings.oneHandedMode,
                privateMode = privateMode,
                languageLabel = java.util.Locale.forLanguageTag(profile.locale.replace('_', '-'))
                    .let { it.getDisplayLanguage(it) },
            )
        }
        inputView?.render(state.value,inputViewSession.toULong(),generation,currentNativePalette())
        updateNavigationAppearance()
    }

    private fun updateNavigationAppearance() {
        window.window?.let { imeWindow ->
            WindowCompat.getInsetsController(imeWindow, imeWindow.decorView)
                .isAppearanceLightNavigationBars = !state.value.darkTheme
        }
    }

    private fun apply(update: EngineUpdate) {
        if (update.generation != generation || speechEditor != null) return
        val connection = currentInputConnection ?: return
        android.os.Trace.beginSection("FumoEditorApply")
        try {
        val predictedSelection = predictedEditorSelection(
            expectedSelections.latest ?: editorSelection, state.value.composition, update.operations)
        if (update.operations.isNotEmpty() && predictedSelection != null) {
            expectedSelections.record(predictedSelection.first, predictedSelection.second)
        }
        // CJK decoders track the composing reading rather than a mirror of
        // committed editor text. Resolve an idle backspace against the editor
        // with the same Rust grapheme counter used for swipe deletion.
        val deletion = update.operations.singleOrNull() as? EditorOperation.DeleteSurrounding
        val count = if (language != InputLanguage.LATIN && deletion?.before == 1 &&
            deletion.after == 0 && state.value.composition.text.isEmpty() &&
            editorInputPolicy(currentInputEditorInfo?.inputType ?: InputType.TYPE_NULL).kind == EditorInputKind.TEXT
        ) {
            val before = connection.getTextBeforeCursor(64, 0)?.toString().orEmpty()
            characterDeletionCount(before, 1u).toInt()
        } else 0
        connection.beginBatchEdit()
        try {
            if (count > 1) connection.deleteSurroundingTextInCodePoints(count, 0)
            else update.operations.forEach { apply(connection, it) }
        } finally {
            connection.endBatchEdit()
        }
        if (update.operations.isNotEmpty() && predictedSelection == null) {
            connection.getExtractedText(android.view.inputmethod.ExtractedTextRequest(), 0)
                ?.let { text ->
                    expectedSelections.record(
                        text.startOffset + text.selectionStart,
                        text.startOffset + text.selectionEnd
                    )
                }
        }
        state.update {
            it.copy(
                composition = update.composition,
                nextKeyProbabilities = update.nextKeyProbabilities,
                candidates = if (settings.suggestions) update.candidates else emptyList()
            )
        }
        refreshAutomaticShift()
        scheduleContextPrediction(update)
        } finally { android.os.Trace.endSection() }
    }

    /** Heavy context inference never joins the serialized keystroke worker. */
    private fun scheduleContextPrediction(update: EngineUpdate) {
        predictionRevision++
        val revision = predictionRevision
        predictionJob?.cancel()
        predictionWords = emptyMap()
        inputView?.setContextPredictions(generation,editorCompletions.map { (id, completion) ->
            org.furrysoftwarefoundation.fumokeyboard.core.Candidate(id, completion.text.toString(), annotation="completion")
        })
        if (!settings.suggestions || !settings.nextWordSuggestions || privateMode || !isInputViewShown || speechEditor != null ||
            update.composition.text.isNotEmpty() || activeSwipeContacts.isNotEmpty()) return
        val info = currentInputEditorInfo ?: return
        if (!org.furrysoftwarefoundation.fumokeyboard.core.editorInputPolicy(info.inputType).allowsSuggestions ||
            info.inputType and InputType.TYPE_MASK_VARIATION in listOf(
                InputType.TYPE_TEXT_VARIATION_PASSWORD, InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
                InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD, InputType.TYPE_TEXT_VARIATION_URI,
                InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS)) return
        val connection = currentInputConnection ?: return
        val expected = generation
        val requestedLanguage = language
        predictionJob = scope.launch {
            delay(150)
            if (generation != expected || revision != predictionRevision || currentInputConnection !== connection) return@launch
            val context = withContext(capsWorker) {
                connection.getTextBeforeCursor(192, 0)?.toString().orEmpty()
            }
            if (context.isBlank()) return@launch
            val words = withContext(predictionWorker) {
                val currentJob = kotlin.coroutines.coroutineContext[Job]
                runCatching {
                    if (!predictionChecked) {
                        predictionChecked = true
                        predictor = NeuralPrediction.openIfInstalled(this@FumoInputMethodService)
                    }
                    predictor?.suggest(context, requestedLanguage, shouldContinue = { currentJob?.isActive != false }).orEmpty()
                }.getOrElse { emptyList() }
            }
            if (generation != expected || revision != predictionRevision || currentInputConnection !== connection ||
                state.value.composition.text.isNotEmpty() || !isInputViewShown || privateMode) return@launch
            predictionWords = words.associateBy { "context:$expected:$revision:$it" }
            inputView?.setContextPredictions(expected,predictionWords.map { (id,word) ->
                org.furrysoftwarefoundation.fumokeyboard.core.Candidate(id,word,annotation="context")
            })
        }
    }

    private fun apply(connection: InputConnection, operation: EditorOperation) {
        if (currentInputEditorInfo?.inputType?.and(InputType.TYPE_MASK_CLASS) == InputType.TYPE_NULL) {
            applyRawEditorOperation(connection, operation)
            return
        }
        when (operation) {
            is EditorOperation.Commit -> connection.commitText(operation.text, 1)
            is EditorOperation.Compose -> {
                connection.setComposingText(operation.text, 1)
                val cursor = operation.cursor.coerceIn(0, operation.text.length)
                if (operation.text.isNotEmpty() && cursor != operation.text.length) {
                    // Compose editors defer their text/selection snapshot until
                    // endBatchEdit. Flush before reading the newly inserted range.
                    connection.endBatchEdit()
                    try {
                        val extracted = connection.getExtractedText(
                            android.view.inputmethod.ExtractedTextRequest(),
                            0
                        )
                        val end = extracted?.let { it.startOffset + it.selectionEnd } ?: return
                        expectedSelections.record(end, end)
                        val absolute = (end - operation.text.length + cursor).coerceAtLeast(0)
                        connection.setSelection(absolute, absolute)
                    } finally {
                        connection.beginBatchEdit()
                    }
                }
            }

            EditorOperation.FinishComposition -> connection.finishComposingText()
            is EditorOperation.DeleteSurrounding -> connection.deleteSurroundingTextInCodePoints(
                operation.before,
                operation.after
            )

            is EditorOperation.MoveCursor -> {
                val extracted =
                    connection.getExtractedText(android.view.inputmethod.ExtractedTextRequest(), 0)
                val cursor = ((extracted?.let { it.startOffset + it.selectionEnd }
                    ?: 0) + operation.delta).coerceAtLeast(0)
                connection.setSelection(cursor, cursor)
            }

            EditorOperation.PerformEnter -> {
                val editor = currentInputEditorInfo
                val action = editorEnterAction(
                    editor?.imeOptions ?: 0,
                    editor?.actionLabel,
                    editor?.actionId ?: 0
                )
                if (action.actionId != null) connection.performEditorAction(action.actionId)
                else connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER))
                    .also {
                        connection.sendKeyEvent(
                            KeyEvent(
                                KeyEvent.ACTION_UP,
                                KeyEvent.KEYCODE_ENTER
                            )
                        )
                    }
            }
        }
    }

    override fun onDisplayCompletions(completions: Array<out CompletionInfo>?) {
        super.onDisplayCompletions(completions)
        val type = currentInputEditorInfo?.inputType ?: return
        if (type and InputType.TYPE_MASK_CLASS != InputType.TYPE_CLASS_TEXT ||
            type and InputType.TYPE_TEXT_FLAG_AUTO_COMPLETE == 0) return
        val revision = ++editorCompletionRevision
        editorCompletions = completions.orEmpty().filter { it.text != null }.mapIndexed { index, completion ->
            "editor:$generation:$revision:$index" to completion
        }.toMap()
        inputView?.setContextPredictions(generation,editorCompletions.map { (id, completion) ->
            org.furrysoftwarefoundation.fumokeyboard.core.Candidate(id,completion.text.toString(), annotation="completion")
        })
    }

    /** TYPE_NULL connections implement hardware key events rather than composing text. */
    private fun applyRawEditorOperation(connection: InputConnection, operation: EditorOperation) {
        fun key(code: Int) {
            val now = SystemClock.uptimeMillis()
            connection.sendKeyEvent(KeyEvent(now,now,KeyEvent.ACTION_DOWN,code,0))
            connection.sendKeyEvent(KeyEvent(now,now,KeyEvent.ACTION_UP,code,0))
        }
        fun text(value: String) {
            val events = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD).getEvents(value.toCharArray())
            if (events != null) events.forEach(connection::sendKeyEvent)
            else connection.sendKeyEvent(KeyEvent(0L,value,KeyCharacterMap.VIRTUAL_KEYBOARD,0))
        }
        when (operation) {
            is EditorOperation.Commit -> text(operation.text)
            is EditorOperation.Compose -> text(operation.text)
            is EditorOperation.DeleteSurrounding -> {
                repeat(operation.before) { key(KeyEvent.KEYCODE_DEL) }
                repeat(operation.after) { key(KeyEvent.KEYCODE_FORWARD_DEL) }
            }
            is EditorOperation.MoveCursor -> repeat(kotlin.math.abs(operation.delta)) {
                key(if (operation.delta < 0) KeyEvent.KEYCODE_DPAD_LEFT else KeyEvent.KEYCODE_DPAD_RIGHT)
            }
            EditorOperation.PerformEnter -> key(KeyEvent.KEYCODE_ENTER)
            EditorOperation.FinishComposition -> Unit
        }
    }

    private fun feedback() {
        if (settings.sound) keySoundPlayer.play(settings.keySound, settings.soundVolume)
        if (settings.vibration) inputView?.performHapticFeedback(android.view.HapticFeedbackConstants.KEYBOARD_TAP)
    }

    override fun dump(fd:java.io.FileDescriptor,writer:java.io.PrintWriter,args:Array<out String>) {
        super.dump(fd,writer,args)
        writer.println("Fumo Rust surface: ${inputView?.debugSurfaceState() ?: "not created"}")
    }

    override fun onDestroy() {
        languageDataClosed = true
        languageDataActivation.clear()
        languageActivationHandler.removeCallbacksAndMessages(null)
        clearPendingSurfaceGeometry()
        discardPending(pendingLanguageActions);discardPending(editorDispatchQueue)
        if (keySoundHandle.isInitialized()) keySoundHandle.value.close()
        inlineAutofill.clear()
        stopRecording()
        clipboard.removePrimaryClipChangedListener(clipboardListener)
        inputView?.close();inputView=null
        scope.cancel()
        workerExecutor.execute {rustIme.close()}
        workerExecutor.shutdown()
        predictionExecutor.execute { predictor?.close() }
        predictionExecutor.shutdown()
        super.onDestroy()
    }

    private fun refreshRustContacts() {
        val names = mutableListOf<String>()
        contentResolver.query(
            ContactsContract.Contacts.CONTENT_URI,
            arrayOf(ContactsContract.Contacts.DISPLAY_NAME_PRIMARY),
            null,
            null,
            null
        )?.use { cursor ->
            val index = cursor.getColumnIndexOrThrow(ContactsContract.Contacts.DISPLAY_NAME_PRIMARY)
            while (cursor.moveToNext()) cursor.getString(index)?.let(names::add)
        }
        rustIme.contacts(names)
    }

    private companion object {
        fun isPrivate(editor: EditorInfo): Boolean {
            return isPrivateEditor(editor.inputType, editor.imeOptions)
        }

        fun String.codePointAtOrNull(index: Int): Int? =
            if (isEmpty() || index !in indices) null else codePointAt(index)

        fun InputMethodSubtype.resolvedLocale(): String? =
            languageTag.ifBlank { @Suppress("DEPRECATION") locale }.takeIf(String::isNotBlank)
    }
}
