package org.furrysoftwarefoundation.fumokeyboard.core

/** An editor generation identifies results that must never be applied to another editor. */
data class EditorSession(
    val generation: Long,
    val inputType: Int = 1,
    val locale: String = "en_US",
    val privateMode: Boolean = false,
    val surroundingBefore: String = "",
    val surroundingAfter: String = "",
    val layout: String = "qwerty",
)

enum class InputLanguage { LATIN, JAPANESE, CHINESE, KOREAN }
enum class LetterCase { LOWER, UPPER }
enum class ShiftMode { OFF, ONE_SHOT, CAPS_LOCK }
enum class SymbolPage { PRIMARY, SECONDARY, NUMBER_PAD }
enum class EnterKey { RETURN, GO, SEARCH, SEND, NEXT, DONE, PREVIOUS, CUSTOM }
enum class KeyboardPanel { NONE, MENU, CLIPBOARD, RESIZE, MEDIA }
data class ImageEntry(val id: String, val path: String, val mimeType: String)
fun supportsImages(types: List<String>): Boolean = types.any { it=="*/*" || it.startsWith("image/") }
fun acceptsImage(types: List<String>, mimeType: String): Boolean = types.any { it=="*/*" || it=="image/*" || it==mimeType }
data class KeyboardChoice(val id: String, val label: String, val detail: String = "")
data class ClipboardEntry(val id: String, val text: String, val createdAt: Long, val pinned: Boolean = false)

sealed interface KeyAction {
    data class NativeInput(val token: ULong, val contacts: List<NativeContact> = emptyList()) : KeyAction
    data class Swipe(val strokes: List<SwipeStroke>) : KeyAction
    data class CancelSwipe(val id: ULong) : KeyAction
    data class Text(val text: String, val x: Int = -1, val y: Int = -1) : KeyAction
    data object Delete : KeyAction
    data class PreviewSwipeDeletion(val units: Int) : KeyAction
    data object CommitSwipeDeletion : KeyAction
    data object CancelSwipeDeletion : KeyAction
    data class DeleteHeld(val held: Boolean) : KeyAction
    data object Space : KeyAction
    data object Enter : KeyAction
    data object Shift : KeyAction
    data object CapsLock : KeyAction
    data object Tab : KeyAction
    data object ShowKeys : KeyAction
    data object DocumentSave : KeyAction
    data object DocumentCancel : KeyAction
    data object Symbols : KeyAction
    data class SelectSymbolPage(val page: SymbolPage) : KeyAction
    data object Emoji : KeyAction
    data object ShowLanguagePicker : KeyAction
    data class SelectKeyboard(val id: String) : KeyAction
    data object NextLanguage : KeyAction
    data object Settings : KeyAction
    data object OpenBitwarden : KeyAction
    data object ToggleToolbarMenu : KeyAction
    data object ResizeKeyboard : KeyAction
    data class SetKeyboardHeight(val scale: Float, val revision: ULong = 0uL) : KeyAction
    data class SetOneHandedMode(val mode: OneHandedMode) : KeyAction
    data object ToggleClipboard : KeyAction
    data object ToggleMedia : KeyAction
    data object ImportImages : KeyAction
    data class SendImage(val id: String) : KeyAction
    data class RemoveImage(val id: String) : KeyAction
    data object ClearClipboard : KeyAction
    data object ToggleClipboardEnabled : KeyAction
    data class PinClipboard(val ids: Set<String>, val pinned: Boolean) : KeyAction
    data class RemoveClipboard(val ids: Set<String>) : KeyAction
    data class SaveClipboard(val id: String?, val text: String) : KeyAction
    data class DeleteClipboard(val text: String) : KeyAction
    data class PasteClipboard(val text: String) : KeyAction
    data object ToggleRecording : KeyAction
    data object Convert : KeyAction
    data object Cancel : KeyAction
    data object ToggleKana : KeyAction
    data class SelectCandidate(val id: String) : KeyAction
    data class ResetSuggestion(val id: String) : KeyAction
    data class MoveCursor(val delta: Int) : KeyAction
    data class MoveTextCursor(val delta: Int) : KeyAction
    data class ChangeClause(val delta: Int) : KeyAction
}
data class NativeContact(val id: ULong, val text: String, val sliding: Boolean, val finished: Boolean)

data class SwipePoint(val x: Float, val y: Float, val time: Long)
data class SwipeStroke(val id: ULong, val points: List<SwipePoint>, val text: String,
    val sliding: Boolean, val finished: Boolean)

data class Candidate(
    val id: String,
    val text: String,
    val reading: String = "",
    val isCorrection: Boolean = false,
    val annotation: String = "",
)


data class Composition(
    val text: String = "",
    val cursor: Int = text.length,
    val reading: String = "",
    val clauses: List<IntRange> = emptyList(),
    val selectedClause: Int = -1,
)

sealed interface EditorOperation {
    data class Commit(val text: String) : EditorOperation
    data class Compose(val text: String, val cursor: Int = 1) : EditorOperation
    data object FinishComposition : EditorOperation
    data class DeleteSurrounding(val before: Int = 1, val after: Int = 0) : EditorOperation
    data class MoveCursor(val delta: Int) : EditorOperation
    data object PerformEnter : EditorOperation
}

data class EngineUpdate(
    val generation: Long,
    val composition: Composition = Composition(),
    val candidates: List<Candidate> = emptyList(),
    val operations: List<EditorOperation> = emptyList(),
    val nextKeyProbabilities: Map<String, Float> = emptyMap(),
)

/** Calls are serialized off the UI thread by the service. Native handles are engine-owned. */
interface KeyboardEngine {
    val language: InputLanguage
    fun start(session: EditorSession): EngineUpdate
    fun process(action: KeyAction): EngineUpdate
    fun selectionChanged(before: String, after: String): EngineUpdate
    fun finish(): EngineUpdate
}

/** Profile request only. Rust resolves the keys and owns the Taffy layout tree. */
data class KeyboardProfile(
    val locale: String = "en_US", val arrangement: String = "qwerty",
    val page: String = "LETTERS", val uppercase: Boolean = false,
    val editorMode: String = "text",
) {
    val id get() = "$locale/$arrangement/$page/$uppercase/$editorMode"
    companion object {
        fun alphabet(locale: String, arrangement: String, letterCase: LetterCase = LetterCase.LOWER,
            mode: String = "text") = KeyboardProfile(locale, arrangement, uppercase = letterCase == LetterCase.UPPER, editorMode = mode)
        fun symbols(locale: String = "en_US", page: SymbolPage = SymbolPage.PRIMARY) =
            KeyboardProfile(locale, page = when(page) { SymbolPage.PRIMARY -> "SYMBOLS"; SymbolPage.SECONDARY -> "MORE_SYMBOLS"; SymbolPage.NUMBER_PAD -> "NUMBER_PAD" })
        fun numeric(phone: Boolean = false) = KeyboardProfile(page = if(phone) "PHONE" else "NUMERIC",
            editorMode = if(phone) "phone" else "number")
    }
}

enum class KeyEffectStyle(val label: String) {
    NONE("None"), HIGHLIGHT("Highlight"), BOUNCE("Bounce"), RIPPLE("Ripple"), GLOW("Glow"), SPARKLE("Sparkle")
}

enum class SwipeTrailStyle { GLOW, RIBBON, MINIMAL }
enum class SwipeTrailColor { THEME, BLUE, PINK, TEAL }
enum class TabletLayoutMode {
    AUTO, SPLIT, DESKTOP, FULL_WIDTH;

    companion object {
        fun fromStoredValue(value: String?): TabletLayoutMode =
            entries.firstOrNull { it.name == value } ?: AUTO
    }
}
enum class OneHandedMode {
    OFF, LEFT, RIGHT;

    companion object {
        fun fromStoredValue(value: String?): OneHandedMode =
            entries.firstOrNull { it.name == value } ?: OFF
    }
}

enum class ShortcutKey { EMOJI, LANGUAGE, NONE }

data class KeyboardKeys(
    val numberRow: Boolean = false,
    val passwordNumberRow: Boolean = true,
    val shortcut: ShortcutKey = ShortcutKey.EMOJI,
    val comma: Boolean = true,
    val period: Boolean = true,
    val emojiRow: Boolean = false,
    val symbolsEmojiRow: Boolean = false,
    val emojiScale: Float = 1f,
)

data class KeyboardUiState(
    val profile: KeyboardProfile,
    val language: InputLanguage = InputLanguage.LATIN,
    val languages: List<KeyboardChoice> = emptyList(),
    val composition: Composition = Composition(),
    val candidates: List<Candidate> = emptyList(),
    val shiftMode: ShiftMode = ShiftMode.OFF,
    val darkTheme: Boolean = false,
    val showEmoji: Boolean = false,
    val keyPreview: Boolean = true,
    val keyboardKeys: KeyboardKeys = KeyboardKeys(),
    val personalizedEmoji: Boolean = false,
    val keyEffectStyle: KeyEffectStyle = KeyEffectStyle.HIGHLIGHT,
    val swipeTyping: Boolean = true,
    val swipeTrailStyle: SwipeTrailStyle = SwipeTrailStyle.GLOW,
    val swipeTrailColor: SwipeTrailColor = SwipeTrailColor.THEME,
    val swipeTrailThickness: Float = 4f,
    val swipeTrailTaper: Float = .8f,
    val swipeTrailHead: Boolean = true,
    val swipeTrailGlow: Boolean = true,
    val showHitTestBorders: Boolean = false,
    val nextKeyProbabilities: Map<String, Float> = emptyMap(),
    val heightScale: Float = 1f,
    val heightRevision: ULong = 0uL,
    val enterKey: EnterKey = EnterKey.RETURN,
    val actionLabel: String = "Enter",
    val split: Boolean = false,
    val tabletLayoutMode: TabletLayoutMode = TabletLayoutMode.AUTO,
    val oneHandedMode: OneHandedMode = OneHandedMode.OFF,
    val privateMode: Boolean = false,
    val panel: KeyboardPanel = KeyboardPanel.NONE,
    val images: List<ImageEntry> = emptyList(),
    val imageMimeTypes: List<String> = emptyList(),
    val mediaMessage: String = "",
    val languageLabel: String = "",
    val clipboardHistory: List<String> = emptyList(),
    val clipboardEntries: List<ClipboardEntry> = emptyList(),
    val clipboardEnabled: Boolean = false,
    val recording: Boolean = false,
    val recordingLevel: Float = 0f,
    val transcribing: Boolean = false,
    val recordingMessage: String = "",
    val activeKeyboardId: String = "",
)
