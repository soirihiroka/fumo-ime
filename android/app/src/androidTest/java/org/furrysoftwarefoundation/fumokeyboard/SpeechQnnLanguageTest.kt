package org.furrysoftwarefoundation.fumokeyboard

import android.os.SystemClock
import android.system.Os
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import uniffi.ime_bindings.speechEngine
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.Precision
import uniffi.ime_speech.use
import java.io.File

/** Opt-in physical HTP validation; no preference changes, model conversion or downloads. */
class SpeechQnnLanguageTest {
    @Test fun missingAcceleratorAssetsUseOriginalOnnxCpuWithoutClaimingHtp() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("enableQnnSpeechTest") == "true")
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val previous = Os.getenv("FUMO_QNN_ENCODER_ASSETS")
        val audio = speechTestAudio(context)
        try {
            Os.unsetenv("FUMO_QNN_ENCODER_ASSETS")
            speechEngine(File(context.noBackupFilesDir, "speech-models").absolutePath).use { engine ->
                val reference = engine.transcribe(ModelId.ENGLISH_TINY, Backend.ONNX, Precision.AUTO, Language.LATIN, audio)
                val fallback = engine.transcribe(ModelId.ENGLISH_TINY, Backend.QNN, Precision.AUTO, Language.LATIN, audio)
                val stats = engine.qnnGraphStats()
                assertEquals(reference.text, fallback.text)
                assertEquals(Backend.ONNX, fallback.backend)
                assertEquals(Precision.INT8, fallback.precision)
                assertEquals(0uL, stats.qnnEncoderRuns)
                assertTrue(stats.cpuEncoderRuns > 0uL)
                assertTrue(stats.fallbackReason.isNotBlank())
            }
        } finally {
            if (previous == null) Os.unsetenv("FUMO_QNN_ENCODER_ASSETS")
            else Os.setenv("FUMO_QNN_ENCODER_ASSETS", previous, true)
        }
    }

    @Test fun originalTinyModelExecutesOnHtpAndMatchesSharedOrtCpu() {
        assumeTrue("Physical HTP test requires enableQnnSpeechTest=true",
            InstrumentationRegistry.getArguments().getString("enableQnnSpeechTest") == "true")
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val previousProfile = Os.getenv("FUMO_QNN_PROFILE")
        var profiles = ""
        val existingProfiles = File(context.noBackupFilesDir, "speech-models").walkTopDown()
            .filter { it.isFile && it.parentFile?.name == "qnn-profiles" }.map { it.absolutePath }.toSet()
        try {
        Os.setenv("FUMO_QNN_PROFILE", "1", true)
        org.furrysoftwarefoundation.fumokeyboard.speech.QnnRuntime.prepareEncoder(context,
            File(context.noBackupFilesDir, "speech-models/moonshine-streaming-tiny"))
        val samples = speechTestAudio(context)
        var qnnNodes = 0L
        speechEngine(File(context.noBackupFilesDir, "speech-models").absolutePath).use { engine ->
            Log.i("FumoSpeechQnn", "NPU discovery only: ${engine.qnnDevice()}")
            assertTrue("Install original optimized English Tiny speech model first",
                engine.models().single { it.id == ModelId.ENGLISH_TINY }.optimized)
            val cpuStart = SystemClock.elapsedRealtimeNanos()
            val cpu = engine.transcribe(ModelId.ENGLISH_TINY, Backend.ONNX, Precision.AUTO, Language.LATIN, samples)
            val cpuNs = SystemClock.elapsedRealtimeNanos() - cpuStart
            val qnnStart = SystemClock.elapsedRealtimeNanos()
            val actual = engine.transcribe(ModelId.ENGLISH_TINY, Backend.QNN, Precision.AUTO, Language.LATIN, samples)
            val qnnNs = SystemClock.elapsedRealtimeNanos() - qnnStart
            val stats = engine.qnnGraphStats()
            profiles = stats.profileDirectory
            qnnNodes = stats.qnnNodes.toLong()
            Log.i("FumoSpeechQnn", "original-model cpuNs=$cpuNs qnnNs=$qnnNs sessions=${stats.sessions} " +
                "assignedQnnNodes=${stats.qnnNodes} assignedCpuNodes=${stats.cpuNodes} " +
                "qnnPartitions=${stats.qnnPartitions} profiles=$profiles text=${actual.text}")
            assertEquals(Backend.QNN, actual.backend)
            assertEquals(Precision.AUTO, actual.precision)
            assertTrue("No consumed HTP encoder result", stats.qnnEncoderRuns > 0uL)
            assertEquals("Reference encoder windows fit the supported domain", 0uL, stats.cpuEncoderRuns)
            assertTrue("No NPU operator assignment", stats.qnnNodes > 0uL)
            assertTrue(cpu.text, cpu.text.isNotBlank())
            assertEquals("Preserve original model transcript", cpu.text, actual.text)
        } // Session destruction finalizes ORT's real execution traces.
        var executedQnn = 0
        var executedCpu = 0
        val files = File(profiles).listFiles().orEmpty().filter {
            it.name.startsWith("speech-qnn-") && it.extension == "json" && it.absolutePath !in existingProfiles }
        assertTrue("Missing actual ORT inference profiles", files.isNotEmpty())
        for (file in files) {
            val events = JSONArray(file.readText())
            for (i in 0 until events.length()) {
                val event = events.optJSONObject(i) ?: continue
                if (event.optString("cat") != "Node") continue
                when (event.optJSONObject("args")?.optString("provider")) {
                    "QNNExecutionProvider" -> executedQnn++
                    "CPUExecutionProvider" -> executedCpu++
                }
            }
        }
        Log.i("FumoSpeechQnn", "actual execution qnnEvents=$executedQnn cpuEvents=$executedCpu compiledQnnNodes=$qnnNodes")
        assertTrue("Registration/assignment alone is insufficient: no actual QNN execution", executedQnn > 0)
        } finally {
            if (previousProfile == null) Os.unsetenv("FUMO_QNN_PROFILE")
            else Os.setenv("FUMO_QNN_PROFILE", previousProfile, true)
            if (profiles.isNotEmpty()) File(profiles).listFiles().orEmpty().filter {
                it.name.startsWith("speech-qnn-") && it.extension == "json" && it.absolutePath !in existingProfiles
            }.forEach { assertTrue("Clean up test-generated QNN profile", it.delete()) }
        }
    }
}
