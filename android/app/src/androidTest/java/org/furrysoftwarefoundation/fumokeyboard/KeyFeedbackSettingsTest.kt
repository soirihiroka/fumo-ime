package org.furrysoftwarefoundation.fumokeyboard

import android.media.SoundPool
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.audio.KeySound
import org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class KeyFeedbackSettingsTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun effectAndSoundSelectionsPersistAcrossSettingsPages() {
        val preferences = KeyboardPreferences(compose.activity)
        val previous = runBlocking { preferences.settings.first() }
        try {
            runBlocking { preferences.update { it.copy(sound = false, keyEffectStyle = KeyEffectStyle.HIGHLIGHT) } }
            compose.onNodeWithText("Appearance").performScrollTo().performClick()
            compose.onNodeWithText("Sparkle").performScrollTo().performClick()
            compose.onNodeWithText("F", useUnmergedTree = true).performClick()
            compose.waitUntil(5_000) {
                runBlocking { preferences.settings.first() }.keyEffectStyle == KeyEffectStyle.SPARKLE
            }
            screenshot("key-effects")
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Sound & vibration").performScrollTo().performClick()
            compose.onNodeWithText("Fumo", substring = false).performScrollTo().performClick()
            compose.onNodeWithContentDescription("Preview Fumo").performClick()
            compose.waitUntil(5_000) { runBlocking { preferences.settings.first() }.keySound == KeySound.FUMO }
            assertFalse("Preview must not enable keypress sound", runBlocking { preferences.settings.first() }.sound)
            screenshot("key-sounds")
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Sound & vibration").performScrollTo().performClick()
            compose.onNodeWithText("Fumo", substring = false).performScrollTo().assertIsSelected()
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Appearance").performScrollTo().performClick()
            compose.onNodeWithText("Sparkle").performScrollTo().assertIsSelected()
        } finally { runBlocking { preferences.update {current->previous.copy(heightRevision=current.heightRevision)} } }
    }

    @Test fun everyBundledSoundDecodesIncludingOriginalFumoMp3() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val sounds = KeySound.entries.filter { it.resource != null }
        val complete = CountDownLatch(sounds.size)
        val statuses = ConcurrentHashMap<Int, Int>()
        val pool = SoundPool.Builder().setMaxStreams(4).build()
        try {
            pool.setOnLoadCompleteListener { _, id, status ->
                statuses[id] = status
                complete.countDown()
            }
            val ids = sounds.associateWith { pool.load(context, requireNotNull(it.resource), 1) }
            assertTrue("Bundled sounds did not finish decoding", complete.await(10, TimeUnit.SECONDS))
            ids.forEach { (sound, id) -> assertEquals("Failed to decode ${sound.label}", 0, statuses[id]) }
        } finally { pool.release() }
    }

    private fun screenshot(name: String) {
        compose.waitForIdle()
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val directory = java.io.File(instrumentation.targetContext.getExternalFilesDir(null), "review").apply { mkdirs() }
        val bitmap = requireNotNull(instrumentation.uiAutomation.takeScreenshot())
        java.io.File(directory, "$name.png").outputStream().use {
            bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
        }
        bitmap.recycle()
    }
}
