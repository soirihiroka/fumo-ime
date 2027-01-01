package org.furrysoftwarefoundation.fumokeyboard

import android.text.InputType
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.ExtractedTextRequest
import android.widget.EditText
import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.ime.EditorSelectionTracker
import org.furrysoftwarefoundation.fumokeyboard.ime.SpeechEditor
import org.junit.Assert.*
import org.junit.Test

class SpeechEditorInstrumentedTest {
    @Test fun editorWithoutExtractedTextUsesKnownUtf16Selection() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync {
            val editor = EditText(instrumentation.targetContext).apply {
                inputType = InputType.TYPE_CLASS_TEXT
                setText("😀 ")
                setSelection(3)
            }
            val connection = object : InputConnectionWrapper(editor.onCreateInputConnection(EditorInfo()), false) {
                override fun getExtractedText(request: ExtractedTextRequest?, flags: Int) = null
            }
            val owner = SpeechEditor(connection, 3, 3)
            val selections = EditorSelectionTracker()
            owner.update("hello", selections)
            assertTrue(owner.ownsSelection(8, 8))
            assertTrue(selections.acknowledge(8, 8))
            owner.update("hello world", selections)
            assertTrue(owner.ownsSelection(14, 14))
            owner.finish()
            assertEquals("😀 hello world", editor.text.toString())
        }
    }

    @Test fun partialsReplaceOnlyDictationAndRemainAfterInputConnectionRestart() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync {
            val editor = EditText(instrumentation.targetContext).apply {
                inputType = InputType.TYPE_CLASS_TEXT
                setText("Before 😀 after")
                setSelection("Before 😀".length)
            }
            val connection = requireNotNull(editor.onCreateInputConnection(EditorInfo()))
            connection.setComposingText(" word", 1)
            val owner = SpeechEditor(connection)
            val selections = EditorSelectionTracker()
            owner.update(" spoken", selections)
            assertEquals("Before 😀 word spoken after", editor.text.toString())
            owner.update(" spoken sentence", selections)
            owner.update("", selections) // An empty hypothesis must not erase visible speech.
            assertEquals("Before 😀 word spoken sentence after", editor.text.toString())
            assertTrue(owner.ownsSelection(editor.selectionStart, editor.selectionEnd))
            assertTrue(selections.acknowledge(editor.selectionStart, editor.selectionEnd))
            owner.finish()
            assertEquals(-1, BaseInputConnection.getComposingSpanStart(editor.text))
            connection.closeConnection()
            val restarted = requireNotNull(editor.onCreateInputConnection(EditorInfo()))
            assertEquals("Before 😀 word spoken sentence after", editor.text.toString())
            restarted.commitText("!", 1)
            assertEquals("Before 😀 word spoken sentence! after", editor.text.toString())
            restarted.deleteSurroundingText(1, 0)
            assertEquals("Before 😀 word spoken sentence after", editor.text.toString())
        }
    }

    @Test fun selectedTextIsReplacedOnceAndFinishingNeverClearsThePartial() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync {
            val editor = EditText(instrumentation.targetContext).apply {
                inputType = InputType.TYPE_CLASS_TEXT
                setText("one old three")
                setSelection(4, 7)
            }
            val owner = SpeechEditor(requireNotNull(editor.onCreateInputConnection(EditorInfo())))
            val selections = EditorSelectionTracker()
            owner.update("new", selections)
            owner.update("new words", selections)
            assertEquals("one new words three", editor.text.toString())
            owner.finish()
            owner.finish()
            assertEquals("one new words three", editor.text.toString())
        }
    }
}
