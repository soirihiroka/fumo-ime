package org.furrysoftwarefoundation.fumokeyboard.ime

import org.furrysoftwarefoundation.fumokeyboard.core.Composition
import org.furrysoftwarefoundation.fumokeyboard.core.EditorOperation

/** Predict ordinary replacement positions in Android UTF-16 coordinates.
 * Ambiguous operations retain the editor snapshot fallback. This avoids reading
 * a stale snapshot to identify our own queued composing-text acknowledgments.
 */
internal fun predictedEditorSelection(
    selection: Pair<Int, Int>, composition: Composition, operations: List<EditorOperation>,
): Pair<Int, Int>? {
    if (selection.first < 0 || selection.second < 0) return null
    if (composition.text.isNotEmpty() && selection.first != selection.second) return null
    var start = selection.first
    var end = selection.second
    var composingStart = if (composition.text.isNotEmpty()) end - composition.cursor else null
    if (composingStart != null && composingStart < 0) return null
    for (operation in operations) {
        when (operation) {
            is EditorOperation.Compose -> {
                // Interior caret updates flush a separate batch in the adapter.
                if (operation.cursor != operation.text.length) return null
                val replacementStart = composingStart ?: minOf(start, end)
                start = replacementStart + operation.text.length
                end = start
                composingStart = replacementStart.takeIf { operation.text.isNotEmpty() }
            }
            is EditorOperation.Commit -> {
                start = (composingStart ?: minOf(start, end)) + operation.text.length
                end = start
                composingStart = null
            }
            EditorOperation.FinishComposition -> composingStart = null
            else -> return null
        }
    }
    return start to end
}
