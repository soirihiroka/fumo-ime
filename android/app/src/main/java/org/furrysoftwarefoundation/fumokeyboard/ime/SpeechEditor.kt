package org.furrysoftwarefoundation.fumokeyboard.ime

import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection

/** Owns only the dictated composing range. Finishing retains visible text. */
internal class SpeechEditor(
    val connection: InputConnection,
    selectionStart: Int = -1,
    selectionEnd: Int = selectionStart
) {
    private var text = ""
    private var selection: Pair<Int, Int> = selectionStart to selectionEnd
    private val anchor: Int

    init {
        connection.finishComposingText()
        connection.getExtractedText(ExtractedTextRequest(), 0)?.let {
            selection = it.startOffset + it.selectionStart to it.startOffset + it.selectionEnd
        }
        anchor = minOf(selection.first, selection.second)
    }

    fun update(transcript: String, selections: EditorSelectionTracker) {
        if (transcript.isEmpty() || transcript == text) return
        if (anchor >= 0) {
            val cursor = anchor + transcript.length // Android editor offsets are UTF-16.
            selection = cursor to cursor
            selections.record(cursor, cursor)
        }
        connection.beginBatchEdit()
        try {
            connection.setComposingText(transcript, 1)
        } finally {
            connection.endBatchEdit()
        }
        text = transcript
    }

    fun ownsSelection(start: Int, end: Int): Boolean = anchor < 0 || selection == start to end

    fun finish() {
        connection.finishComposingText()
    }

}
