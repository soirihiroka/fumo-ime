package org.furrysoftwarefoundation.fumokeyboard.bridge

import android.content.Context
import java.util.Locale
import org.furrysoftwarefoundation.fumokeyboard.core.*
import uniffi.ime_bindings.InputEngine
import uniffi.ime_bindings.defaultSettings
import uniffi.ime_core.Action
import uniffi.ime_core.EditorKind
import uniffi.ime_core.Language
import uniffi.ime_core.Operation
import uniffi.ime_core.Session
import uniffi.ime_dictionary.UserEntry
import uniffi.ime_engine.Request
import uniffi.ime_engine.Response
import uniffi.ime_key.keyFromCharacter

/** Android editor adaptation only. UniFFI owns the native protocol and lifetime. */
class RustIme(private val context: Context,private val storageNamespace:String="rust-ime",private val useSystemVocabulary:Boolean=true,
    private val onLanguageDataReady: (String) -> Unit = {}) : AutoCloseable {
    private val activatedLanguageData = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
    @Volatile private var closed = false
    private val nativeHandle = lazy {
        android.os.Trace.beginSection("FumoEngineCreate")
        try {
            LanguageData.prepare(context)
            InputEngine(context.createDeviceProtectedStorageContext().noBackupFilesDir.resolve(storageNamespace).absolutePath)
        }
        finally { android.os.Trace.endSection() }
    }
    private val native get() = nativeHandle.value

    fun engine(language: InputLanguage): KeyboardEngine = Adapter(language)
    private val sharedEngine = lazy { native.sharedHandle() }
    val sharedHandle get() = sharedEngine.value
    // Configuration may finish before Android creates the input view. The
    // decoder already exists in that case, even if no view has requested its
    // cheap shared Arc handle yet.
    fun availableSharedHandle() = if(nativeHandle.isInitialized()) sharedHandle else null
    fun applyNativeConfiguration(token:ULong) = uniffi.ime_render.applyNativeConfiguration(token,sharedHandle,currentGeneration)
    private var currentGeneration=0L
    fun nativeInput(token: ULong): EngineUpdate = uniffi.ime_render.processNativeEditorInput(token, sharedHandle,currentGeneration).toAndroid()

    fun configure(
        suggestions: Boolean,
        personalizedSuggestions: Boolean,
        autoCorrection: Boolean,
        lowercaseSuggestions: Boolean = false,
        nextWordSuggestions: Boolean = true,
        emojiSuggestions: Boolean = true,
        doubleSpacePeriod: Boolean = true,
        blockPotentiallyOffensive: Boolean = true,
        autoCapitalization: Boolean = true,
    ): EngineUpdate =
        update(Request.Configure(defaultSettings().copy(
            suggestions = suggestions,
            nextWordPredictions = suggestions && nextWordSuggestions,
            emojiSuggestions = emojiSuggestions,
            doubleSpacePeriod = doubleSpacePeriod,
            blockPotentiallyOffensive = blockPotentiallyOffensive,
            personalizedSuggestions = personalizedSuggestions,
            autoCorrection = autoCorrection,
            autoCapitalization = autoCapitalization,
            candidateCount = 48uL,
            lowercaseSuggestions = lowercaseSuggestions,
        )))

    fun spellcheck(locale: String, word: String, limit: Int): uniffi.ime_latin.SpellcheckResult {
        refreshSystemVocabulary(InputLanguage.LATIN, locale)
        return (native.request(Request.Spellcheck(portableLocale(locale), word, limit.coerceAtLeast(0).toULong())) as Response.Spellcheck).v1
    }

    fun latinWords(locale: String): List<uniffi.ime_dictionary.UserWord> =
        (native.request(Request.LatinWords(portableLocale(locale))) as Response.LatinWords).v1

    fun addLatinWord(locale: String, word: String, shortcut: String?, frequency: Int = 250) {
        native.request(Request.AddLatinWord(portableLocale(locale), word, frequency.coerceIn(0, 255).toUByte(), shortcut))
    }

    fun removeLatinWord(locale: String, word: String) {
        native.request(Request.RemoveLatinWord(portableLocale(locale), word))
    }

    fun clearLearning(language: InputLanguage, locale: String) {
        native.request(Request.ClearLearning(language.toEngine(), portableLocale(locale)))
    }

    fun cjkWords(language: InputLanguage, locale: String): List<UserEntry> =
        (native.request(Request.CjkWords(language.toEngine(), portableLocale(locale))) as Response.CjkWords).v1

    fun addCjkWord(language: InputLanguage, locale: String, reading: String, text: String) {
        native.request(Request.AddCjkWord(language.toEngine(),
            UserEntry(portableLocale(locale), reading, text, "", 0u, 0u, false, 0u)))
    }

    fun removeCjkWord(language: InputLanguage, locale: String, reading: String, text: String) {
        native.request(Request.RemoveCjkWord(language.toEngine(), portableLocale(locale), reading, text))
    }

    fun contacts(names: List<String>) { native.request(Request.Contacts(names)) }
    fun clearContacts() { native.request(Request.ClearContacts) }

    fun importChineseCodeTable(scheme:String,source:String):ULong =
        (native.request(Request.ImportChineseCodeTable(scheme,source)) as Response.ImportedCodeTable).entries


    override fun close() { closed = true; if(sharedEngine.isInitialized()) sharedEngine.value.close(); if(nativeHandle.isInitialized()) native.close() }

    private inner class Adapter(override val language: InputLanguage) : KeyboardEngine {
        override fun start(session: EditorSession): EngineUpdate {
            currentGeneration=session.generation
            val hadLanguageData = LanguageData.installed(context, session.locale)
            LanguageData.request(context, session.locale) { result ->
                result.onSuccess {
                    // Another installer (for example Settings) may win the
                    // lock. Availability of THIS engine, rather than who did
                    // the download, determines whether it needs restarting.
                    if (!closed && (!hadLanguageData || it.changed) &&
                        activatedLanguageData.add(LanguageData.id(session.locale) + ":" + it.token))
                        onLanguageDataReady(session.locale)
                }
            }
            if(useSystemVocabulary)refreshSystemVocabulary(language, session.locale)
            val editor=session.toEngine()
            native.request(Request.InputScheme(language.toEngine(),if(editor.kind==EditorKind.TEXT) session.layout else "qwerty"))
            return update(Request.Start(language.toEngine(), editor))
        }

        override fun process(action: KeyAction): EngineUpdate {
            if (action is KeyAction.NativeInput) return nativeInput(action.token)
            return update(
            if (action is KeyAction.ResetSuggestion) {
                Request.ResetSuggestion(action.id)
            } else if (action == KeyAction.Space && language == InputLanguage.JAPANESE) {
                Request.JapaneseSpace
            } else if (action is KeyAction.Text && action.text.codePointCount(0, action.text.length) == 1) {
                val codepoint = action.text.codePointAt(0)
                Request.Press(cachedKey(codepoint), Character.isUpperCase(codepoint), action.x, action.y)
            } else Request.Input(action.toEngine()),
            )
        }

        override fun selectionChanged(before: String, after: String) = update(Request.SelectionChanged(before, after))
        override fun finish() = update(Request.Finish)
    }

    private fun refreshSystemVocabulary(language: InputLanguage, locale: String) {
        native.request(Request.ExternalVocabulary(language.toEngine(), portableLocale(locale), systemVocabulary(context, locale)))
    }

    private fun update(request: Request): EngineUpdate = native.editorRequest(request).toAndroid()
}


internal fun InputLanguage.toEngine() = when (this) {
    InputLanguage.LATIN -> Language.LATIN
    InputLanguage.JAPANESE -> Language.JAPANESE
    InputLanguage.CHINESE -> Language.CHINESE
    InputLanguage.KOREAN -> Language.KOREAN
}

private fun portableLocale(locale: String): Locale = Locale.forLanguageTag(locale.replace('_', '-'))

internal fun EditorSession.toEngine(): Session {
    val policy = editorInputPolicy(inputType)
    val kind = when (policy.kind) {
        EditorInputKind.RAW -> EditorKind.RAW
        EditorInputKind.TEXT -> EditorKind.TEXT
        EditorInputKind.PASSWORD -> EditorKind.PASSWORD
        EditorInputKind.NUMBER -> EditorKind.NUMBER
        EditorInputKind.PHONE -> EditorKind.PHONE
        EditorInputKind.DATETIME -> EditorKind.DATE_TIME
        EditorInputKind.URL -> EditorKind.URL
        EditorInputKind.EMAIL -> EditorKind.EMAIL
    }
    return Session(generation, kind,
        policy.allowsSuggestions, policy.automaticCaps != 0,
        portableLocale(locale), privateMode, surroundingBefore, surroundingAfter,
        allowAutoCorrection = policy.allowsAutoCorrection,
        allowAutoSpace = policy.allowsAutoSpace)
}

internal fun KeyAction.toEngine(): Action = when (this) {
    is KeyAction.Swipe -> Action.Swipe(strokes.map { stroke -> uniffi.ime_core.SwipeStroke(
        stroke.id,stroke.points.map { uniffi.ime_core.SwipePoint(it.x,it.y,it.time.toULong()) },
        stroke.text,stroke.sliding,stroke.finished) })
    is KeyAction.CancelSwipe -> Action.CancelSwipe(id)
    is KeyAction.Text -> Action.Text(text, x, y)
    KeyAction.Delete -> Action.Delete
    KeyAction.Space -> Action.Space
    KeyAction.Enter -> Action.Enter
    KeyAction.Convert -> Action.Convert
    KeyAction.Cancel -> Action.Cancel
    KeyAction.ToggleKana -> Action.ToggleKana
    is KeyAction.SelectCandidate -> Action.SelectCandidate(id)
    is KeyAction.MoveCursor -> Action.MoveCursor(delta)
    is KeyAction.ChangeClause -> Action.ChangeClause(delta)
    else -> error("UI-only action sent to engine: $this")
}

internal fun uniffi.ime_core.EditorUpdate.toAndroid(): EngineUpdate {
    val source = composition
    val text = source.text
    return EngineUpdate(generation,
        Composition(text, byteOffsetToUtf16(text, source.cursor.toInt()), source.reading,
            source.clauses.map { byteOffsetToUtf16(text, it.start.toInt()) until byteOffsetToUtf16(text, it.end.toInt()) },
            source.selectedClause),
        emptyList(),
        operations.map { operation -> when (operation) {
            is Operation.Commit -> EditorOperation.Commit(operation.text)
            is Operation.Compose -> EditorOperation.Compose(operation.text, byteOffsetToUtf16(operation.text, operation.cursor.toInt()))
            Operation.FinishComposition -> EditorOperation.FinishComposition
            is Operation.DeleteSurrounding -> EditorOperation.DeleteSurrounding(operation.before.toInt(), operation.after.toInt())
            is Operation.MoveCursor -> EditorOperation.MoveCursor(operation.delta)
            Operation.PerformEnter -> EditorOperation.PerformEnter
        } },
        emptyMap(),
    )
}

internal fun byteOffsetToUtf16(text: String, byteOffset: Int): Int {
    require(byteOffset >= 0)
    var bytes = 0
    var utf16 = 0
    while (utf16 < text.length && bytes < byteOffset) {
        val codePoint = text.codePointAt(utf16)
        bytes += when {
            codePoint <= 0x7f || codePoint in 0xd800..0xdfff -> 1
            codePoint <= 0x7ff -> 2
            codePoint <= 0xffff -> 3
            else -> 4
        }
        utf16 += Character.charCount(codePoint)
    }
    require(bytes == byteOffset) { "Offset $byteOffset is not a UTF-8 character boundary" }
    return utf16
}

// Key identities and Unicode spellings are immutable. Avoid dozens of generated
// FFI calls/serialization round trips for the same alphabet on every keystroke.
private val portableKeys = java.util.concurrent.ConcurrentHashMap<Int, uniffi.ime_key.Key>()
private fun cachedKey(codepoint: Int): uniffi.ime_key.Key = portableKeys[codepoint] ?: keyFromCharacter(codepoint.toUInt()).also {
    if (portableKeys.size < 512) portableKeys.putIfAbsent(codepoint, it)
}
