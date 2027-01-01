package org.furrysoftwarefoundation.fumokeyboard.ime

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EditorPrivacyTest {
    @Test fun variationsAreInterpretedWithinTheirInputClass() {
        assertFalse(isPrivateEditor(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI, 0))
        assertTrue(isPrivateEditor(InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD, 0))
        for (variation in listOf(InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)) {
            assertTrue(isPrivateEditor(InputType.TYPE_CLASS_TEXT or variation, 0))
        }
    }

    @Test fun editorCanDisablePersonalizationForAnyInputClass() {
        assertTrue(isPrivateEditor(InputType.TYPE_CLASS_TEXT, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING))
        assertTrue(isPrivateEditor(InputType.TYPE_CLASS_PHONE, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING))
    }
}
