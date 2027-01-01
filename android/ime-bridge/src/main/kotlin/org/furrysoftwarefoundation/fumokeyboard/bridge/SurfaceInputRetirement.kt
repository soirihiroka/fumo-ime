package org.furrysoftwarefoundation.fumokeyboard.bridge

/** Tracks transport ownership only; it never changes decoded text or ranking. */
internal class SurfaceInputRetirement {
    private val failed=mutableSetOf<Long>()
    private val active=mutableSetOf<ULong>()
    private val interrupted=mutableSetOf<ULong>()
    fun failed(epoch:Long) {failed.add(epoch);interrupted.addAll(active)}
    fun contact(epoch:Long,id:ULong,finished:Boolean) {
        if(finished){active.remove(id);interrupted.remove(id)}
        else {active.add(id);if(epoch in failed)interrupted.add(id)}
    }
    fun pointersReleased() {active.clear()}
    /** Call only after pointer/callback delivery is idle. Finished callbacks
     * arriving after failure can therefore withdraw their pending cancellation. */
    fun cancellations():List<ULong> = interrupted.toList().also {interrupted.clear()}
    fun retired() {failed.clear()}
}
