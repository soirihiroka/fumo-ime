package org.furrysoftwarefoundation.fumokeyboard.ime

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.furrysoftwarefoundation.fumokeyboard.core.EnterKey
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.core.ShiftMode
import org.furrysoftwarefoundation.fumokeyboard.core.EditorInputKind
import org.furrysoftwarefoundation.fumokeyboard.core.editorInputPolicy

/** One Android action mapping drives both the displayed key and its execution. */
internal data class EditorEnterAction(val key: EnterKey, val label: String, val actionId: Int?)

internal fun editorEnterAction(
    imeOptions: Int,
    label: CharSequence? = null,
    actionId: Int = 0,
): EditorEnterAction {
    val id = imeOptions and EditorInfo.IME_MASK_ACTION
    // Launcher search fields can set NO_ENTER_ACTION as well as SEARCH. Preserve
    // their explicit search contract, for both the key icon and submission.
    if (imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0 && id != EditorInfo.IME_ACTION_SEARCH) {
        return EditorEnterAction(EnterKey.RETURN, "Enter", null)
    }
    label?.toString()?.takeIf { it.isNotBlank() }?.let {
        return EditorEnterAction(EnterKey.CUSTOM, it, actionId)
    }
    val key = when (id) {
        EditorInfo.IME_ACTION_GO -> EnterKey.GO
        EditorInfo.IME_ACTION_SEARCH -> EnterKey.SEARCH
        EditorInfo.IME_ACTION_SEND -> EnterKey.SEND
        EditorInfo.IME_ACTION_NEXT -> EnterKey.NEXT
        EditorInfo.IME_ACTION_DONE -> EnterKey.DONE
        EditorInfo.IME_ACTION_PREVIOUS -> EnterKey.PREVIOUS
        else -> return EditorEnterAction(EnterKey.RETURN, "Enter", null)
    }
    return EditorEnterAction(key, key.name.lowercase().replaceFirstChar(Char::uppercase), id)
}

internal fun editorLayoutMode(inputType: Int): String {
    return editorInputPolicy(inputType).kind.layoutMode
}

/** Automatic casing applies only to scripts with a case distinction. Hindi Shift is a manual alternate layer. */
internal fun automaticCapsRequest(inputType: Int, language: InputLanguage, locale: String = "en_US"): Int {
    return if (language == InputLanguage.LATIN && locale.substringBefore('_').substringBefore('-') !in setOf("he", "iw", "ar", "hi")) editorInputPolicy(inputType).automaticCaps else 0
}

internal fun automaticShift(
    inputType: Int,
    language: InputLanguage,
    cursorCapsMode: Int,
    locale: String = "en_US"
): ShiftMode {
    val requested = automaticCapsRequest(inputType, language, locale)
    // TextUtils also reports CAP_WORDS at a paragraph start when only
    // CAP_SENTENCES was requested. That position starts a sentence too.
    val paragraphStart = requested and InputType.TYPE_TEXT_FLAG_CAP_SENTENCES != 0 &&
        cursorCapsMode and InputType.TYPE_TEXT_FLAG_CAP_WORDS != 0
    return if (cursorCapsMode and requested != 0 || paragraphStart) ShiftMode.ONE_SHOT else ShiftMode.OFF
}

/** Literal editor layout selection never overwrites the user's language. */
internal fun keyboardForEditor(
    profile: org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard,
    inputType: Int
): org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard =
    if (editorInputPolicy(inputType).kind in setOf(EditorInputKind.PASSWORD, EditorInputKind.RAW) && profile.language != InputLanguage.LATIN)
        org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard("en_US", "qwerty")
    else profile
