package org.furrysoftwarefoundation.fumokeyboard.bridge

import org.junit.Assert.*
import org.junit.Test

class SurfaceRecoveryTest {
    @Test fun repeatedDriverFailureCannotCreateAnUnboundedRetryLoop() {
        val recovery=SurfaceRecovery()
        assertEquals(listOf(16L,64L,256L),List(3){recovery.failed()})
        repeat(100){assertNull(recovery.failed())}
        recovery.activated()
        assertEquals(16L,recovery.failed())
    }
}
