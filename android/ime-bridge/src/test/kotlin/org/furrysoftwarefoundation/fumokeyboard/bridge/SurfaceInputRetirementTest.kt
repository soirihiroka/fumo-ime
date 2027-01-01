package org.furrysoftwarefoundation.fumokeyboard.bridge

import org.junit.Assert.*
import org.junit.Test

class SurfaceInputRetirementTest {
    @Test fun aQueuedFinalAfterFailureMustNotBeCanceled() {
        val state=SurfaceInputRetirement()
        state.contact(1,10u,true)
        state.contact(1,11u,false)
        state.failed(1)
        state.contact(1,11u,true)
        state.pointersReleased()
        assertTrue(state.cancellations().isEmpty())
    }
    @Test fun completedPeerSurvivesWhileUnfinishedAndLateHeldContactsAreCanceled() {
        val state=SurfaceInputRetirement()
        state.contact(1,10u,false);state.contact(1,11u,false);state.failed(1)
        state.contact(1,10u,true);state.contact(1,12u,false)
        state.pointersReleased()
        assertEquals(setOf(11uL,12uL),state.cancellations().toSet())
        assertTrue(state.cancellations().isEmpty())
    }
    @Test fun oldReleasedContactsCannotAccumulateAcrossLaterSurfaceFailures() {
        val state=SurfaceInputRetirement()
        repeat(1000){state.contact(1,it.toULong(),false);state.pointersReleased()}
        state.failed(1)
        assertTrue(state.cancellations().isEmpty())
        state.retired();state.contact(2,2000u,false)
        assertTrue(state.cancellations().isEmpty())
    }
}
