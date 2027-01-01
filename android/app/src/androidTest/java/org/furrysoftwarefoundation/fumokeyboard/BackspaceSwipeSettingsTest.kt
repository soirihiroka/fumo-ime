package org.furrysoftwarefoundation.fumokeyboard

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.data.BackspaceSwipeMode
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.junit.Rule
import org.junit.Test

class BackspaceSwipeSettingsTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun backspaceSwipeChoicePersistsAcrossSettingsPages() {
        val preferences = KeyboardPreferences(compose.activity)
        val previous = runBlocking { preferences.settings.first() }
        try {
            runBlocking { preferences.update { it.copy(backspaceSwipeMode = BackspaceSwipeMode.CHARACTERS) } }
            compose.onNodeWithText("Typing & suggestions").performScrollTo().performClick()
            compose.onNodeWithText("Backspace left swipe").performScrollTo().assertIsDisplayed()
            compose.onNodeWithText("Backspace left swipe").performClick()
            compose.onNodeWithText("Words").performClick()
            compose.waitUntil(5_000) {
                runBlocking { preferences.settings.first() }.backspaceSwipeMode == BackspaceSwipeMode.WORDS
            }
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Typing & suggestions").performScrollTo().performClick()
            compose.onNodeWithText("Backspace left swipe").performScrollTo().assertIsDisplayed()
            compose.onNodeWithText("Backspace left swipe").performClick()
            compose.onNodeWithText("Characters").performClick()
            compose.waitUntil(5_000) {
                runBlocking { preferences.settings.first() }.backspaceSwipeMode == BackspaceSwipeMode.CHARACTERS
            }
        } finally { runBlocking { preferences.update {current->previous.copy(heightRevision=current.heightRevision)} } }
    }
}
