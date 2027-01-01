package org.furrysoftwarefoundation.fumokeyboard.ime

/** Matches delayed/coalesced editor acknowledgments to edits made by this IME. */
internal class EditorSelectionTracker {
    private val pending = ArrayDeque<Pair<Int, Int>>()

    val latest: Pair<Int, Int>? get() = pending.lastOrNull()

    fun record(start: Int, end: Int) {
        val selection = start to end
        if (pending.lastOrNull() != selection) pending.addLast(selection)
        while (pending.size > 64) pending.removeFirst()
    }

    fun acknowledge(start: Int, end: Int): Boolean {
        // A fast reversal can queue 1,2,3,2 before Android reports the
        // first 2. Keep later acknowledgments rather than consuming that 3.
        val index = pending.indexOfFirst { it.first == start && it.second == end }
        if (index < 0) return false
        repeat(index + 1) { pending.removeFirst() }
        return true
    }

    fun clear() = pending.clear()
}
