package org.furrysoftwarefoundation.fumokeyboard.bridge

import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.core.EditorSession
import org.furrysoftwarefoundation.fumokeyboard.core.EditorInputKind
import org.furrysoftwarefoundation.fumokeyboard.core.editorInputPolicy
import android.text.InputType
import org.junit.Assert.assertEquals
import org.junit.Test

class RustImeMappingTest {
    @Test
    fun languagesUseGeneratedTypes() {
        assertEquals(uniffi.ime_core.Language.LATIN, InputLanguage.LATIN.toEngine())
        assertEquals(uniffi.ime_core.Language.JAPANESE, InputLanguage.JAPANESE.toEngine())
        assertEquals(uniffi.ime_core.Language.CHINESE, InputLanguage.CHINESE.toEngine())
        assertEquals(uniffi.ime_core.Language.KOREAN, InputLanguage.KOREAN.toEngine())
    }

    @Test
    fun utf8ByteOffsetsBecomeAndroidUtf16Offsets() {
        val text = "a😀日"
        assertEquals(0, byteOffsetToUtf16(text, 0))
        assertEquals(1, byteOffsetToUtf16(text, 1))
        assertEquals(3, byteOffsetToUtf16(text, 5))
        assertEquals(4, byteOffsetToUtf16(text, 8))
    }

    @Test fun editorSessionsCarryTheSameFieldPolicyAsTheDisplayedKeyboard() {
        val kinds = mapOf(EditorInputKind.RAW to uniffi.ime_core.EditorKind.RAW,
            EditorInputKind.TEXT to uniffi.ime_core.EditorKind.TEXT,
            EditorInputKind.PASSWORD to uniffi.ime_core.EditorKind.PASSWORD,
            EditorInputKind.NUMBER to uniffi.ime_core.EditorKind.NUMBER,
            EditorInputKind.PHONE to uniffi.ime_core.EditorKind.PHONE,
            EditorInputKind.DATETIME to uniffi.ime_core.EditorKind.DATE_TIME,
            EditorInputKind.URL to uniffi.ime_core.EditorKind.URL,
            EditorInputKind.EMAIL to uniffi.ime_core.EditorKind.EMAIL)
        for (inputClass in listOf(InputType.TYPE_NULL, InputType.TYPE_CLASS_TEXT, InputType.TYPE_CLASS_NUMBER,
            InputType.TYPE_CLASS_PHONE, InputType.TYPE_CLASS_DATETIME)) {
            for (variation in 0..0xe0 step 0x10) for (flags in listOf(0, InputType.TYPE_TEXT_FLAG_CAP_SENTENCES,
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, InputType.TYPE_TEXT_FLAG_AUTO_COMPLETE,
                InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, InputType.TYPE_TEXT_FLAG_MULTI_LINE)) {
                val type = inputClass or variation or flags
                val policy = editorInputPolicy(type)
                val session = EditorSession(generation = 37, inputType = type, locale = "en_US",
                    surroundingBefore = "before", surroundingAfter = "after").toEngine()
                assertEquals(kinds[policy.kind], session.kind)
                assertEquals(policy.allowsSuggestions, session.allowSuggestions)
                assertEquals(policy.automaticCaps != 0, session.autoCapitalize)
                assertEquals(policy.allowsAutoCorrection, session.allowAutoCorrection)
                assertEquals(policy.allowsAutoSpace, session.allowAutoSpace)
                assertEquals("before", session.surroundingBefore)
                assertEquals("after", session.surroundingAfter)
            }
        }
    }

}
