package org.furrysoftwarefoundation.fumokeyboard.bridge

import org.junit.Assert.*
import org.junit.Test

class InputActivityFenceTest {
    @Test fun rawUpIsNotIdleUntilBothNativeCallbackAndPostedMarkerComplete() {
        val fence = InputActivityFence()
        fence.down(4, true)
        assertFalse(fence.idle)
        fence.callbackPosted()
        val marker = requireNotNull(fence.up(4))
        assertFalse(fence.idle) // Older download-ready callback must defer here.
        assertFalse(fence.callbackFinished())
        assertTrue(fence.delivered(marker))
    }
    @Test fun newDownInvalidatesAnOlderUpMarkerIncludingMultitouch() {
        val fence = InputActivityFence()
        fence.down(1, true)
        val old = requireNotNull(fence.up(1))
        fence.down(2, true)
        assertFalse(fence.delivered(old))
        fence.down(3, false)
        assertNull(fence.up(2))
        assertFalse(fence.idle)
        val last = requireNotNull(fence.up(3))
        assertTrue(fence.delivered(last))
    }
    @Test fun accessibilityAndUiCallbacksAlsoFenceActivationWithoutPhysicalPointers() {
        val fence = InputActivityFence()
        fence.callbackPosted()
        fence.callbackPosted()
        assertFalse(fence.idle)
        assertFalse(fence.callbackFinished())
        assertTrue(fence.callbackFinished())
    }
    @Test fun pauseDoesNotEraseCallbacksAlreadyPostedByNative() {
        val fence = InputActivityFence()
        fence.down(1, true)
        fence.callbackPosted()
        val old = fence.cancel()
        fence.resetPointers()
        assertFalse(fence.delivered(old))
        assertFalse(fence.idle)
        assertTrue(fence.callbackFinished())
    }
}
