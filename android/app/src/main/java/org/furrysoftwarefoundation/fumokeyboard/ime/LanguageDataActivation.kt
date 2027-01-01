package org.furrysoftwarefoundation.fumokeyboard.ime

/** A completed pack is consumed once at a structural editor boundary, never on a timer. */
internal class LanguageDataActivation {
    private var pending: String? = null
    data class Idle(
        val visible: Boolean = true,
        val speech: Boolean = true,
        val decoder: Boolean = true,
        val editor: Boolean = true,
        val pointers: Boolean = true,
        val compositionEmpty: Boolean = true,
        val mainKeyboard: Boolean = true,
    ) {
        val ready: Boolean get() = visible && speech && decoder && editor && pointers && compositionEmpty && mainKeyboard
    }
    fun available(pack: String, current: String) { if (pack == current) pending = pack }
    fun clear() { pending = null }
    fun pendingFor(current: String): Boolean {
        if (pending != current) pending = null
        return pending != null
    }
    fun consume(current: String, idle: Idle): Boolean {
        if (!pendingFor(current) || !idle.ready) return false
        clear()
        return true
    }
}
