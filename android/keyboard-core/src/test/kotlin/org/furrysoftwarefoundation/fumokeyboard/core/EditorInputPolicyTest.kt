package org.furrysoftwarefoundation.fumokeyboard.core

import android.text.InputType
import org.junit.Assert.*
import org.junit.Test

class EditorInputPolicyTest {
    @Test fun numericProfilesKeepTheRendererOutOfTheProseInputTransport() {
        assertEquals("number", KeyboardProfile.numeric().editorMode)
        assertEquals("phone", KeyboardProfile.numeric(true).editorMode)
    }
    @Test fun everyAndroidInputClassKeepsItsOwnVariationSemantics() {
        val classes = mapOf(InputType.TYPE_NULL to EditorInputKind.RAW,
            InputType.TYPE_CLASS_TEXT to EditorInputKind.TEXT,
            InputType.TYPE_CLASS_NUMBER to EditorInputKind.NUMBER,
            InputType.TYPE_CLASS_PHONE to EditorInputKind.PHONE,
            InputType.TYPE_CLASS_DATETIME to EditorInputKind.DATETIME)
        // URI and numeric-password/date share bit values. Class wins even when
        // an editor supplies text-looking flags alongside another class.
        for ((inputClass, kind) in classes) for (variation in 0..0xf0 step 0x10) {
            if (inputClass == InputType.TYPE_CLASS_TEXT) continue
            val policy = editorInputPolicy(inputClass or variation or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES)
            assertEquals("class=$inputClass variation=$variation", kind, policy.kind)
            assertFalse(policy.allowsSuggestions)
            assertFalse(policy.allowsAutoCorrection)
            assertFalse(policy.allowsAutoSpace)
            assertEquals(0, policy.automaticCaps)
        }
    }

    @Test fun textVariationsRetainTheirLayoutAndFlagContracts() {
        val caps = InputType.TYPE_TEXT_FLAG_CAP_WORDS
        val specialized = mapOf(InputType.TYPE_TEXT_VARIATION_URI to EditorInputKind.URL,
            InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS to EditorInputKind.EMAIL,
            InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS to EditorInputKind.EMAIL,
            InputType.TYPE_TEXT_VARIATION_PASSWORD to EditorInputKind.PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD to EditorInputKind.PASSWORD,
            InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD to EditorInputKind.PASSWORD)
        for (variation in 0..0xe0 step 0x10) {
            val policy = editorInputPolicy(InputType.TYPE_CLASS_TEXT or variation or caps)
            val kind = specialized[variation] ?: EditorInputKind.TEXT
            assertEquals("variation=$variation", kind, policy.kind)
            assertEquals(if (kind == EditorInputKind.TEXT) caps else 0, policy.automaticCaps)
            assertEquals(kind !in setOf(EditorInputKind.PASSWORD, EditorInputKind.URL) && variation != InputType.TYPE_TEXT_VARIATION_FILTER,
                policy.allowsSuggestions)
            assertFalse(policy.allowsAutoCorrection)
        }
    }

    @Test fun applicationCompletionAndNoSuggestionsOverrideCorrectionFlags() {
        for (variation in 0..0xe0 step 0x10) {
            for (flag in listOf(InputType.TYPE_TEXT_FLAG_AUTO_COMPLETE, InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS)) {
                val policy = editorInputPolicy(InputType.TYPE_CLASS_TEXT or variation or flag or
                    InputType.TYPE_TEXT_FLAG_AUTO_CORRECT or InputType.TYPE_TEXT_FLAG_MULTI_LINE)
                assertFalse(policy.allowsSuggestions)
                assertFalse(policy.allowsAutoCorrection)
            }
        }
    }

    @Test fun correctionsRespectSingleLineAndBrowserEditorOptIn() {
        for (variation in listOf(InputType.TYPE_TEXT_VARIATION_NORMAL, InputType.TYPE_TEXT_VARIATION_PERSON_NAME,
            InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS, InputType.TYPE_TEXT_VARIATION_SHORT_MESSAGE,
            InputType.TYPE_TEXT_VARIATION_LONG_MESSAGE, InputType.TYPE_TEXT_VARIATION_EMAIL_SUBJECT,
            InputType.TYPE_TEXT_VARIATION_PHONETIC, InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT)) {
            val type = InputType.TYPE_CLASS_TEXT or variation
            assertFalse(editorInputPolicy(type).allowsAutoCorrection)
            assertTrue(editorInputPolicy(type or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT).allowsAutoCorrection)
            assertEquals(variation != InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT,
                editorInputPolicy(type or InputType.TYPE_TEXT_FLAG_MULTI_LINE).allowsAutoCorrection)
        }
    }

    @Test fun formNamesAndNonProseFieldsNeverGainAutomaticSpaces() {
        for (variation in 0..0xe0 step 0x10) {
            val type = InputType.TYPE_CLASS_TEXT or variation or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
            val policy = editorInputPolicy(type)
            assertEquals("variation=$variation", policy.kind == EditorInputKind.TEXT &&
                variation != InputType.TYPE_TEXT_VARIATION_PERSON_NAME, policy.allowsAutoSpace)
        }
        val name = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PERSON_NAME
        assertFalse(editorInputPolicy(name).allowsAutoSpace)
        assertFalse(editorInputPolicy(name).allowsAutoCorrection)
        assertTrue(editorInputPolicy(name or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT).allowsAutoCorrection)
    }
}
