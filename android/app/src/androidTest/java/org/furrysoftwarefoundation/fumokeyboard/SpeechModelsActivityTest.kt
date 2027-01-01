package org.furrysoftwarefoundation.fumokeyboard

import android.content.Context
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class SpeechModelsActivityTest {
    @get:Rule val compose = createAndroidComposeRule<SpeechModelsActivity>()

    @Test fun languagesHaveSeparateSectionsAndLicenseCanBeDeclined() {
        val preferences = compose.activity.getSharedPreferences("speech", Context.MODE_PRIVATE)
        val key = "moonshine_streaming_mit_v1"
        val existed = preferences.contains(key)
        val accepted = preferences.getBoolean(key, false)
        preferences.edit().putBoolean(key, false).commit()
        try {
            val list = compose.onNode(hasScrollToIndexAction())
            list.performScrollToNode(hasText("English"))
            compose.onAllNodesWithText("English")[0].assertIsDisplayed()
            list.performScrollToNode(hasText("Japanese"))
            compose.onAllNodesWithText("Japanese")[0].assertIsDisplayed()
            list.performScrollToNode(hasText("Chinese (Mandarin)"))
            compose.onNodeWithText("Chinese (Mandarin)").assertIsDisplayed()
            val download = hasClickAction() and hasText("Download", substring = true)
            list.performScrollToNode(download)
            compose.onAllNodes(download)[0].performClick()
            compose.onNodeWithText("Moonshine streaming model license").assertIsDisplayed()
            compose.onNodeWithText("Agree and download").assertIsDisplayed()
            compose.onNodeWithText("Cancel").performClick()
            compose.onNodeWithText("Agree and download").assertDoesNotExist()
            assertFalse(preferences.getBoolean(key, false))
        } finally {
            preferences.edit().apply { if (existed) putBoolean(key, accepted) else remove(key) }.commit()
        }
    }
}
