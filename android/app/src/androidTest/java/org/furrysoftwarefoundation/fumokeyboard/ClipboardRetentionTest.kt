package org.furrysoftwarefoundation.fumokeyboard

import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.data.ClipboardHistory
import org.junit.Assert.*
import org.junit.Test
import java.io.File

class ClipboardRetentionTest {
    @Test fun historySurvivesAgeCountAndStoreRecreationUntilExplicitDeletion() {
        val directory = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "clipboard-retention-test").apply { mkdirs() }
        try {
            val file = File(directory, "clips.json")
            var now = 1L
            val history = ClipboardHistory(file) { now }
            history.setEnabled(true)
            val longClip = "日本語😀".repeat(3000)
            history.add(longClip)
            repeat(150) { history.add("clip-$it") }
            val pinned = history.entries().first().id
            history.pin(setOf(pinned), true)
            now += 100L * 365 * 24 * 60 * 60 * 1000
            val reopened = ClipboardHistory(file) { now }
            assertEquals(151, reopened.entries().size)
            assertTrue(reopened.read().contains(longClip))
            reopened.setEnabled(false)
            assertEquals(151, reopened.entries().size)
            reopened.remove(setOf(pinned))
            assertEquals(150, ClipboardHistory(file) { now }.entries().size)
        } finally { directory.deleteRecursively() }
    }
}
