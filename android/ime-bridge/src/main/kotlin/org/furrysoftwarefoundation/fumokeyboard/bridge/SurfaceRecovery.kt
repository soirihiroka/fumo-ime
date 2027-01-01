package org.furrysoftwarefoundation.fumokeyboard.bridge

/** A renderer failure gets a fresh native scene, never a poisoned scene reuse.
 * Retries are bounded per real window activation, rather than per frame. */
internal class SurfaceRecovery {
    private var failures = 0
    fun failed(): Long? = when (++failures) { 1 -> 16L; 2 -> 64L; 3 -> 256L; else -> null }
    fun canAttempt():Boolean = failures<=3
    fun activated() { failures = 0 }
}
