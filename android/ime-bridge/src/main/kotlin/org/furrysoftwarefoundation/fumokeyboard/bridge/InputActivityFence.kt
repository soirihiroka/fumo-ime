package org.furrysoftwarefoundation.fumokeyboard.bridge

import java.util.concurrent.atomic.AtomicInteger

/** Pointer state is main-owned; native callbacks can be posted from the frame thread. */
internal class InputActivityFence {
    private val pointers = mutableSetOf<Int>()
    private val callbacks = AtomicInteger()
    private var epoch = 0L
    private var deliveryPending = false
    val idle: Boolean get() = pointers.isEmpty() && !deliveryPending && callbacks.get() == 0

    fun down(id: Int, newGesture: Boolean) {
        if (newGesture) pointers.clear()
        pointers.add(id)
        deliveryPending = true
        epoch++
    }
    fun up(id: Int): Long? {
        pointers.remove(id)
        epoch++
        return epoch.takeIf { pointers.isEmpty() }
    }
    fun cancel(): Long {
        pointers.clear()
        deliveryPending = true
        return ++epoch
    }
    /** Called by a main marker posted AFTER synchronous nativeTouch delivery. */
    fun delivered(expected: Long): Boolean {
        if (epoch == expected && pointers.isEmpty()) deliveryPending = false
        return idle
    }
    fun resetPointers() {
        pointers.clear()
        deliveryPending = false
        epoch++
    }
    fun callbackPosted() { callbacks.incrementAndGet() }
    fun callbackFinished(): Boolean {
        check(callbacks.decrementAndGet() >= 0)
        return idle
    }
}
