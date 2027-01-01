package org.furrysoftwarefoundation.fumokeyboard

import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_bindings.speechEngine
import uniffi.ime_core.Language
import uniffi.ime_speech.*
import java.io.File
import android.text.InputType
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import org.furrysoftwarefoundation.fumokeyboard.ime.SpeechEditor
import org.furrysoftwarefoundation.fumokeyboard.ime.EditorSelectionTracker

/** Opt-in device proof: downloads the selected model into the actual on-demand cache. */
class SpeechTranscriptionTest {
    @Test fun downloadedModelTranscribesReferencePcmOnAndroid() {
        val backend = when (InstrumentationRegistry.getArguments().getString("speechBackend", "cpu")) {
            "cpu" -> Backend.CPU
            "vulkan" -> Backend.VULKAN
            "hexagon" -> Backend.HEXAGON
            else -> error("speechBackend must be cpu, vulkan or hexagon; GPU tests must not use Automatic")
        }
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val samples = speechTestAudio(context)
        speechEngine(File(context.noBackupFilesDir, "speech-models").absolutePath).use { engine ->
            if (backend == Backend.VULKAN) Log.i("FumoSpeechTest", "Required Vulkan adapter: ${engine.vulkanDevice()}")
            engine.download(ModelId.ENGLISH_TINY, object : DownloadProgress {
                override fun update(downloaded: ULong, total: ULong): Boolean = true
            })
            assertTrue(engine.models().single { it.id == ModelId.ENGLISH_TINY }.installed)
            val start = System.nanoTime()
            val result = engine.transcribe(ModelId.ENGLISH_TINY, backend, Precision.AUTO, Language.LATIN, requireNotNull(samples))
            assertEquals("Requested backend must execute", backend, result.backend)
            if (backend == Backend.HEXAGON) {
                val stats = engine.hexagonStats()
                Log.i("FumoSpeechTest", "Hexagon: $stats")
                assertTrue("Hardware outputs must contribute to recognition", stats.used > 0uL)
            }
            Log.i("FumoSpeechTest", "backend=${result.backend}; text=${result.text}; timeMs=${(System.nanoTime()-start)/1_000_000}")
            assertEquals("The tribal chief then called for the boy and presented him with shifty pieces of gold.", result.text)
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            lateinit var editor: EditText
            lateinit var owner: SpeechEditor
            val selections = EditorSelectionTracker()
            instrumentation.runOnMainSync {
                editor = EditText(context).apply {
                    inputType = InputType.TYPE_CLASS_TEXT
                    setText("Before: ")
                    setSelection(text.length)
                }
                owner = SpeechEditor(requireNotNull(editor.onCreateInputConnection(EditorInfo())))
            }
            engine.stream(ModelId.ENGLISH_TINY, Language.LATIN, backend, Precision.AUTO).use { stream ->
                stream.setContext("The tribal chieftain presented gold to the boy.")
                var revision = 0uL
                var partials = 0
                val started = System.nanoTime()
                requireNotNull(samples).chunked(1600).forEachIndexed { index, frame ->
                    stream.append(frame)
                    if (index % 10 == 9) stream.poll()?.let { update ->
                        assertTrue(update.revision > revision)
                        revision = update.revision
                        assertTrue(update.text.endsWith(update.provisionalText))
                        if (update.text.isNotEmpty()) {
                            assertFalse(update.isFinal)
                            partials++
                            instrumentation.runOnMainSync { owner.update(update.text, selections) }
                            Log.i("FumoSpeechTest", "partial audioMs=${(index+1)*100}; elapsedMs=${(System.nanoTime()-started)/1_000_000}; text=${update.text}")
                        }
                    }
                }
                assertTrue("Speech must appear before microphone input ends", partials > 0)
                stream.finishInput()
                var finalText = ""
                do {
                    val update = requireNotNull(stream.poll())
                    finalText = update.text
                    instrumentation.runOnMainSync { owner.update(update.text, selections) }
                } while (!update.isFinal)
                assertTrue(finalText.split(' ').size >= 5)
                instrumentation.runOnMainSync {
                    owner.finish()
                    assertEquals("Before: $finalText", editor.text.toString())
                    val restarted = requireNotNull(editor.onCreateInputConnection(EditorInfo()))
                    restarted.commitText("!", 1)
                    assertEquals("Before: $finalText!", editor.text.toString())
                }
            }
            if (InstrumentationRegistry.getArguments().getString("speechAllSizes") == "true") {
            engine.download(ModelId.ENGLISH_MEDIUM, object : DownloadProgress {
                override fun update(downloaded: ULong, total: ULong): Boolean = true
            })
            val baseStarted = System.nanoTime()
            val base = engine.transcribe(ModelId.ENGLISH_MEDIUM, backend, Precision.AUTO, Language.LATIN, requireNotNull(samples))
            Log.i("FumoSpeechTest", "Moonshine Medium Streaming text=${base.text}; timeMs=${(System.nanoTime()-baseStarted)/1_000_000}")
            assertEquals("The tribal chieftain called for the boy, and presented him with fifty pieces of gold.", base.text)
            }
        }
    }
}
