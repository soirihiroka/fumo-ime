package org.furrysoftwarefoundation.fumokeyboard.core

import android.text.InputType

/** Android's class owns the meaning of its variation and flag bits. */
enum class EditorInputKind(val layoutMode: String) {
    RAW("raw"), TEXT("text"), PASSWORD("password"), NUMBER("number"),
    PHONE("phone"), DATETIME("datetime"), URL("url"), EMAIL("email"),
}

data class EditorInputPolicy(
    val kind: EditorInputKind,
    val allowsSuggestions: Boolean,
    val automaticCaps: Int,
    val allowsAutoCorrection: Boolean,
    val allowsAutoSpace: Boolean,
)

/**
 * Shared by the displayed keyboard and decoder session, including TYPE_NULL.
 * Flag semantics follow Android InputType and LatinIME InputAttributes:
 * https://android.googlesource.com/platform/packages/inputmethods/LatinIME/+/master/java/src/com/android/inputmethod/latin/InputAttributes.java
 * Email address completion remains available when the editor allows suggestions.
 */
fun editorInputPolicy(inputType: Int): EditorInputPolicy {
    val inputClass = inputType and InputType.TYPE_MASK_CLASS
    val variation = inputType and InputType.TYPE_MASK_VARIATION
    val kind = when (inputClass) {
        InputType.TYPE_NULL -> EditorInputKind.RAW
        InputType.TYPE_CLASS_NUMBER -> EditorInputKind.NUMBER
        InputType.TYPE_CLASS_PHONE -> EditorInputKind.PHONE
        InputType.TYPE_CLASS_DATETIME -> EditorInputKind.DATETIME
        InputType.TYPE_CLASS_TEXT -> when (variation) {
            InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD -> EditorInputKind.PASSWORD
            InputType.TYPE_TEXT_VARIATION_URI -> EditorInputKind.URL
            InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
            InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS -> EditorInputKind.EMAIL
            else -> EditorInputKind.TEXT
        }
        else -> EditorInputKind.TEXT
    }
    val suggestions = inputClass == InputType.TYPE_CLASS_TEXT && kind !in setOf(EditorInputKind.PASSWORD, EditorInputKind.URL) &&
        variation != InputType.TYPE_TEXT_VARIATION_FILTER &&
        inputType and (InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or InputType.TYPE_TEXT_FLAG_AUTO_COMPLETE) == 0
    val caps = if (inputClass == InputType.TYPE_CLASS_TEXT && kind == EditorInputKind.TEXT) {
        inputType and (InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS or
            InputType.TYPE_TEXT_FLAG_CAP_WORDS or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES)
    } else 0
    val explicitCorrection = inputType and InputType.TYPE_TEXT_FLAG_AUTO_CORRECT != 0
    val multiline = inputType and InputType.TYPE_TEXT_FLAG_MULTI_LINE != 0
    // Android browser editors opt in explicitly; ordinary multiline text may
    // use the user's correction preference even without AUTO_CORRECT.
    val correction = suggestions && kind == EditorInputKind.TEXT &&
        (explicitCorrection || (multiline && variation != InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT))
    // Form names must not gain an invisible trailing space on candidate pick.
    // Address, password, raw-key, and numeric contexts also stay literal.
    val autoSpace = inputClass == InputType.TYPE_CLASS_TEXT && kind == EditorInputKind.TEXT &&
        variation != InputType.TYPE_TEXT_VARIATION_PERSON_NAME
    return EditorInputPolicy(kind, suggestions, caps, correction, autoSpace)
}
