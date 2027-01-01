package org.furrysoftwarefoundation.fumokeyboard.ime

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EditorSelectionTrackerTest {
    @Test fun delayedTypingAcknowledgmentsAreNotExternalCursorMoves() {
        val tracker = EditorSelectionTracker()
        tracker.record(1, 1)
        tracker.record(2, 2)
        tracker.record(3, 3)
        assertTrue(tracker.acknowledge(1, 1))
        assertTrue(tracker.acknowledge(2, 2))
        assertTrue(tracker.acknowledge(3, 3))
        assertFalse(tracker.acknowledge(1, 1))
    }

    @Test fun typingThenDeletingDoesNotMistakeDelayedOwnEditsForCursorMoves() {
        val tracker = EditorSelectionTracker()
        for (position in listOf(1, 2, 3, 2, 1, 0)) tracker.record(position, position)
        for (position in listOf(1, 2, 3, 2, 1, 0)) {
            assertTrue("Lost own cursor acknowledgment $position", tracker.acknowledge(position, position))
        }
        assertFalse(tracker.acknowledge(1, 1))
    }

    @Test fun coalescedEditsDiscardOlderAcknowledgmentsAndEditorSwitchClearsAll() {
        val tracker = EditorSelectionTracker()
        tracker.record(1, 1)
        tracker.record(2, 2)
        tracker.record(3, 3)
        assertTrue(tracker.acknowledge(3, 3))
        assertFalse(tracker.acknowledge(1, 1))
        tracker.record(4, 4)
        tracker.clear()
        assertFalse(tracker.acknowledge(4, 4))
    }
}
