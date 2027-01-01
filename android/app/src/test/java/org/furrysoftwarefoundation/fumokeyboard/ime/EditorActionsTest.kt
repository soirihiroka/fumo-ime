package org.furrysoftwarefoundation.fumokeyboard.ime

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.furrysoftwarefoundation.fumokeyboard.core.EnterKey
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.core.ShiftMode
import org.junit.Assert.*
import org.junit.Test

class EditorActionsTest {
    @Test fun uncasedScriptsNeverAutomaticallySelectTheHindiAlternateLayer() {
        val caps=InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        for(locale in listOf("he_IL","ar_SA","hi_IN")) {
            assertEquals(0,automaticCapsRequest(InputType.TYPE_CLASS_TEXT or caps,InputLanguage.LATIN,locale))
            assertEquals(ShiftMode.OFF,automaticShift(InputType.TYPE_CLASS_TEXT or caps,InputLanguage.LATIN,caps,locale))
        }
    }

    @Test fun japaneseAndChineseDoNotInheritEnglishSentenceCaps() {
        val caps = InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_CAP_WORDS or InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS
        val text = InputType.TYPE_CLASS_TEXT or caps
        assertEquals(ShiftMode.OFF, automaticShift(text, InputLanguage.JAPANESE, caps))
        assertEquals(ShiftMode.OFF, automaticShift(text, InputLanguage.CHINESE, caps))
        assertEquals(ShiftMode.ONE_SHOT, automaticShift(text, InputLanguage.LATIN, caps))
    }

    @Test fun englishCapsRespectCursorContextAndInputClass() {
        val caps = InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        assertEquals(ShiftMode.OFF, automaticShift(InputType.TYPE_CLASS_TEXT or caps, InputLanguage.LATIN, 0))
        assertEquals(ShiftMode.OFF, automaticShift(InputType.TYPE_CLASS_TEXT, InputLanguage.LATIN, caps))
        assertEquals(ShiftMode.OFF, automaticShift(InputType.TYPE_CLASS_NUMBER or caps, InputLanguage.LATIN, caps))
        assertEquals(ShiftMode.ONE_SHOT, automaticShift(InputType.TYPE_CLASS_TEXT or caps, InputLanguage.LATIN, caps))
        assertEquals(ShiftMode.ONE_SHOT, automaticShift(InputType.TYPE_CLASS_TEXT or caps,
            InputLanguage.LATIN, InputType.TYPE_TEXT_FLAG_CAP_WORDS))
    }

    @Test fun launcherSearchWinsOverNoEnterFlagAndMultilineStillHasReturn() {
        val options = EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        assertEquals(EditorEnterAction(EnterKey.SEARCH, "Search", EditorInfo.IME_ACTION_SEARCH), editorEnterAction(options))
        assertEquals(EditorEnterAction(EnterKey.SEARCH, "Search", EditorInfo.IME_ACTION_SEARCH),
            editorEnterAction(options or EditorInfo.IME_FLAG_NO_ENTER_ACTION))
        assertEquals(EnterKey.SEARCH, editorEnterAction(0x42000003).key)
        assertEquals(EditorEnterAction(EnterKey.RETURN, "Enter", null),
            editorEnterAction(EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_ENTER_ACTION))
    }

    @Test fun customLabelAndIdStayTogetherEvenWhenLabelMatchesStandardAction() {
        assertEquals(EditorEnterAction(EnterKey.CUSTOM, "Search", 42),
            editorEnterAction(EditorInfo.IME_ACTION_DONE, "Search", 42))
        assertEquals(EnterKey.DONE, editorEnterAction(EditorInfo.IME_ACTION_DONE, " ").key)
        assertNull(editorEnterAction(EditorInfo.IME_ACTION_UNSPECIFIED).actionId)
        assertNull(editorEnterAction(EditorInfo.IME_ACTION_NONE).actionId)
    }

    @Test fun variationsAreOnlyInterpretedForTextEditors() {
        assertEquals("url", editorLayoutMode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI))
        assertEquals("email", editorLayoutMode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS))
        assertEquals("number", editorLayoutMode(InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD))
        assertEquals("datetime", editorLayoutMode(InputType.TYPE_CLASS_DATETIME or InputType.TYPE_DATETIME_VARIATION_DATE))
        assertEquals("raw", editorLayoutMode(InputType.TYPE_NULL))
    }
    @Test fun passwordKeyboardUsesEnglishWithoutChangingTheSelectedProfile() {
        val japanese = org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard("ja_JP", "gojuon")
        val chinese = org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard("zh_CN", "qwerty")
        val english = org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard("en_US", "qwerty")
        for (variation in listOf(InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)) {
            val input = InputType.TYPE_CLASS_TEXT or variation or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            assertEquals(english, keyboardForEditor(japanese, input))
            assertEquals(english, keyboardForEditor(chinese, input))
            assertEquals(ShiftMode.OFF, automaticShift(input, InputLanguage.LATIN, InputType.TYPE_TEXT_FLAG_CAP_SENTENCES))
        }
        assertEquals(japanese, keyboardForEditor(japanese, InputType.TYPE_CLASS_TEXT))
        assertEquals(chinese, keyboardForEditor(chinese, InputType.TYPE_CLASS_TEXT))
        val dvorak = org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard("en_US", "dvorak")
        assertEquals(dvorak, keyboardForEditor(dvorak, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD))
    }

    @Test fun addressAndRawEditorsNeverRequestAutomaticCaps() {
        val caps = InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS or InputType.TYPE_TEXT_FLAG_CAP_WORDS or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        for (variation in listOf(InputType.TYPE_TEXT_VARIATION_URI, InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
            InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)) {
            val type = InputType.TYPE_CLASS_TEXT or variation or caps
            assertEquals(0, automaticCapsRequest(type, InputLanguage.LATIN))
            assertEquals(ShiftMode.OFF, automaticShift(type, InputLanguage.LATIN, caps))
        }
        for (type in listOf(InputType.TYPE_NULL, InputType.TYPE_CLASS_NUMBER, InputType.TYPE_CLASS_PHONE, InputType.TYPE_CLASS_DATETIME)) {
            assertEquals(0, automaticCapsRequest(type or caps, InputLanguage.LATIN))
        }
        val japanese = org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard("ja_JP", "gojuon")
        assertEquals("en_US", keyboardForEditor(japanese, InputType.TYPE_NULL).locale)
    }
}
