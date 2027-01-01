package org.furrysoftwarefoundation.fumokeyboard.ime

import org.furrysoftwarefoundation.fumokeyboard.core.Composition
import org.furrysoftwarefoundation.fumokeyboard.core.EditorOperation
import org.junit.Assert.*
import org.junit.Test

class EditorSelectionPredictionTest {
    @Test fun composingReplacementUsesUtf16RangeRatherThanNotificationAge() {
        assertEquals(11 to 11, predictedEditorSelection(10 to 10, Composition("😀a"),
            listOf(EditorOperation.Compose("😀ab", 4))))
        assertEquals(0 to 0, predictedEditorSelection(1 to 1, Composition("a"),
            listOf(EditorOperation.Compose("", 0), EditorOperation.FinishComposition)))
    }
    @Test fun finishingAndCommittingRetainsTheCorrectReplacementOrigin() {
        assertEquals(3 to 3, predictedEditorSelection(2 to 2, Composition("hi"),
            listOf(EditorOperation.Commit("hey"), EditorOperation.FinishComposition)))
        assertEquals(3 to 3, predictedEditorSelection(2 to 2, Composition("hi"),
            listOf(EditorOperation.FinishComposition, EditorOperation.Commit(" "))))
        assertEquals(6 to 6, predictedEditorSelection(8 to 3, Composition(),
            listOf(EditorOperation.Commit("cat"))))
    }
    @Test fun ambiguousPositionsKeepTheEditorSnapshotFallback() {
        assertNull(predictedEditorSelection(2 to 2, Composition("hi"),
            listOf(EditorOperation.Compose("hi", 1))))
        assertNull(predictedEditorSelection(2 to 2, Composition(),
            listOf(EditorOperation.DeleteSurrounding())))
        assertNull(predictedEditorSelection(-1 to -1, Composition(),
            listOf(EditorOperation.Commit("a"))))
    }
}
