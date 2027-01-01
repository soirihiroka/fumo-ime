package org.furrysoftwarefoundation.fumokeyboard.data

import org.junit.Assert.*
import org.junit.Test

class KeyboardHeightRevisionTest {
    private fun native(before: KeyboardSettings, scale: Float, revision: Long) =
        reconcileKeyboardHeight(before, before.copy(heightScale = scale, heightRevision = revision), 10_000L)

    @Test fun reorderedNativeWritesCannotUndoTheLatestDrag() {
        val first = native(KeyboardSettings(), 1.1f, 100L)
        val latest = native(first, 1.3f, 103L)
        for (revision in listOf(102L, 100L, 101L)) {
            assertEquals(latest, native(latest, .8f, revision))
        }
        // UP can repeat the final request without manufacturing a new revision.
        assertEquals(latest, native(latest, 1.3f, 103L))
    }

    @Test fun laterExternalSliderSupersedesNativeDragAndRejectsItsLateDelivery() {
        val drag = native(KeyboardSettings(), 1.3f, 100L)
        val slider = reconcileKeyboardHeight(drag, drag.copy(heightScale = .9f), 5_000L)
        assertEquals(5_000L, slider.heightRevision)
        assertEquals(.9f, slider.heightScale, 0f)
        assertEquals(slider, native(slider, 1.3f, 100L))
        val laterDrag = native(slider, 1.2f, 5_001L)
        assertEquals(1.2f, laterDrag.heightScale, 0f)
        assertEquals(5_001L, laterDrag.heightRevision)
    }

    @Test fun externalSliderRemainsOrderedWhenClockRepeatsOrMovesBackwards() {
        val previous = KeyboardSettings(heightScale = 1.2f, heightRevision = 5_000L)
        for (clock in listOf(5_000L, 4_000L)) {
            val next = reconcileKeyboardHeight(previous, previous.copy(heightScale = 1f), clock)
            assertEquals(5_001L, next.heightRevision)
            assertEquals(1f, next.heightScale, 0f)
        }
    }

    @Test fun staleHeightCannotDiscardUnrelatedSettingsAndUnrelatedWritesDoNotAdvanceHeight() {
        val previous = KeyboardSettings(heightScale = 1.2f, heightRevision = 100L)
        val theme = reconcileKeyboardHeight(previous, previous.copy(darkTheme = true), 5_000L)
        assertTrue(theme.darkTheme)
        assertEquals(previous.heightRevision, theme.heightRevision)
        val stale = reconcileKeyboardHeight(theme, theme.copy(heightScale = .8f, heightRevision = 90L, keyPreview = false), 5_001L)
        assertTrue(stale.darkTheme)
        assertFalse(stale.keyPreview)
        assertEquals(1.2f, stale.heightScale, 0f)
        assertEquals(100L, stale.heightRevision)
    }

    @Test fun explicitSnapshotRestorationIsAFreshExternalHeightIntent() {
        val saved = KeyboardSettings(heightScale = .85f, heightRevision = 10L, darkTheme = true)
        val modified = saved.copy(heightScale = 1.3f, heightRevision = 100L, darkTheme = false)
        val restored = reconcileKeyboardHeight(modified, saved.copy(heightRevision = modified.heightRevision), 5_000L)
        assertEquals(.85f, restored.heightScale, 0f)
        assertEquals(5_000L, restored.heightRevision)
        assertTrue(restored.darkTheme)
        assertEquals(restored, native(restored, 1.3f, 100L))
    }
}
