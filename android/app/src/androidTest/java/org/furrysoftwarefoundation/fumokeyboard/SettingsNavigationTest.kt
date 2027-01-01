package org.furrysoftwarefoundation.fumokeyboard

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class SettingsNavigationTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun dictionaryLanguagesAndBackNavigation() {
        compose.onNodeWithText("Enable keyboard").assertDoesNotExist()
        compose.onNodeWithText("Set up your keyboard").performClick()
        compose.onNodeWithText("1. Enable keyboard").assertIsDisplayed()
        compose.onNodeWithText("2. Choose keyboard").assertIsDisplayed()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Languages & input").performClick()
        compose.onNodeWithText("Personal dictionary").performClick()
        for ((language, field) in listOf("English (US)" to "Shortcut (optional)", "日本語" to "Kana reading", "中文（简体）" to "Pinyin reading")) {
            compose.onNodeWithText(language).performClick()
            compose.onNodeWithText(field).assertIsDisplayed()
            compose.onNodeWithText("Save word").assertIsNotEnabled()
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Personal dictionary").assertIsDisplayed()
        }
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Voice typing").assertIsDisplayed()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Typing & suggestions").performClick()
        compose.onNodeWithText("Auto-correction").assertIsDisplayed()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Appearance").performClick()
        compose.onNodeWithText("Split in landscape").assertIsDisplayed()
    }
}
