package org.furrysoftwarefoundation.fumokeyboard.ime

import org.junit.Assert.*
import org.junit.Test

class LanguageDataActivationTest {
    @Test fun everyBusyBoundaryRetainsThePendingPackUntilTrulyIdle() {
        val gate = LanguageDataActivation()
        gate.available("es", "es")
        val idle = LanguageDataActivation.Idle()
        for (busy in listOf(idle.copy(visible=false),idle.copy(speech=false),idle.copy(decoder=false),
            idle.copy(editor=false),idle.copy(pointers=false),idle.copy(compositionEmpty=false),idle.copy(mainKeyboard=false))) {
            assertFalse(gate.consume("es",busy))
            assertTrue(gate.pendingFor("es"))
        }
        assertTrue(gate.consume("es",idle))
        assertFalse(gate.consume("es",idle))
    }
    @Test fun aDifferentProfileCannotActivateAnOlderDownload() {
        val gate = LanguageDataActivation()
        gate.available("ja", "es")
        assertFalse(gate.pendingFor("es"))
        gate.available("es", "es")
        assertFalse(gate.consume("ko",LanguageDataActivation.Idle()))
        assertFalse(gate.pendingFor("es"))
    }
    @Test fun hiddenCompletionWaitsForReopeningOrANaturalNewStart() {
        val gate = LanguageDataActivation()
        gate.available("en", "en")
        assertFalse(gate.consume("en",LanguageDataActivation.Idle(visible=false)))
        assertTrue(gate.pendingFor("en"))
        assertTrue(gate.consume("en",LanguageDataActivation.Idle()))
        gate.available("en", "en")
        gate.clear()
        assertFalse(gate.consume("en",LanguageDataActivation.Idle()))
        // A download that completes during that Start must remain deferred.
        gate.available("en", "en")
        assertFalse(gate.consume("en",LanguageDataActivation.Idle(decoder=false)))
        assertTrue(gate.consume("en",LanguageDataActivation.Idle()))
    }
}
