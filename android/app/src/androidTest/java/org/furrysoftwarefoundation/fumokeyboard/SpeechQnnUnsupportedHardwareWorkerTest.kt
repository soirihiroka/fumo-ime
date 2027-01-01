package org.furrysoftwarefoundation.fumokeyboard

import android.content.Context
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardOpenOption
import java.security.MessageDigest
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.furrysoftwarefoundation.fumokeyboard.speech.QnnEncoderAssets
import org.furrysoftwarefoundation.fumokeyboard.speech.RemoteSpeechSession
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import uniffi.ime_bindings.speechEngine
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.Precision
import uniffi.ime_speech.use

/** Opt-in SDM845 regression. Use installed files or the isolated QA test fixture. */
class SpeechQnnUnsupportedHardwareWorkerTest {
    private data class Run(
        val final: RemoteSpeechSession.Update,
        val updates: List<RemoteSpeechSession.Update>,
        val pid: Int,
    )

    private suspend fun recognize(
        context: Context,
        audio: List<Float>,
        backend: Backend,
        namespace: String,
    ): Run = withContext(Dispatchers.Main) {
        val worker = RemoteSpeechSession(context, qnnTestCacheNamespace = namespace)
        try {
            worker.start(ModelId.ENGLISH_TINY, Language.LATIN, backend, "", Precision.AUTO)
            assertNotEquals("Inference stays outside the app process", android.os.Process.myPid(), worker.workerPid)
            val updates = mutableListOf<RemoteSpeechSession.Update>()
            val progressive = mutableSetOf<String>()
            for (chunk in audio.chunked(16_000)) {
                worker.append(chunk)
                worker.poll()?.let { update ->
                    updates += update
                    if (!update.isFinal && update.text.isNotBlank()) progressive += update.text
                }
            }
            assertTrue("Recognition must grow before finishInput", progressive.size >= 2)
            worker.finishInput()
            val final = withTimeout(20_000) {
                var update = worker.poll()
                update?.let(updates::add)
                while (update?.isFinal != true) {
                    update = worker.poll()
                    update?.let(updates::add)
                }
                requireNotNull(update)
            }
            assertTrue("The public recording must produce text", final.text.isNotBlank())
            Run(final, updates.toList(), worker.workerPid)
        } finally {
            worker.close()
            withContext(NonCancellable) { worker.awaitTermination() }
        }
    }

    private val modelFiles = listOf(
        "adapter.ort", "cross_kv.ort", "decoder_kv.ort", "encoder.ort",
        "frontend.model.ort", "frontend.weights.ort", "streaming_config.json", "tokenizer.bin",
    )

    private fun modelHashes(directory: File): Map<String, String> = modelFiles.associateWith { name ->
        val file = File(directory, name)
        check(file.isFile) { "Install original optimized English Tiny first: $name" }
        file.inputStream().use { input ->
            val hash = MessageDigest.getInstance("SHA-256")
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                hash.update(buffer, 0, count)
            }
            hash.digest().joinToString("") { "%02x".format(it.toInt() and 255) }
        }
    }

    @Test fun unsupportedHtpKeepsProgressiveOriginalCpuRecognition(): Unit = runBlocking {
        assumeTrue("Run only on the known unsupported SDM845 with expectQnnCpuFallback=true",
            InstrumentationRegistry.getArguments().getString("expectQnnCpuFallback") == "true")
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val modelRoot = File(context.noBackupFilesDir, "speech-models")
        val modelDirectory = File(modelRoot, "moonshine-streaming-tiny")
        val fixture = InstrumentationRegistry.getArguments().getString("useSpeechFixture") == "true"
        if (!fixture) {
            verifyRecognition(context, modelRoot, modelDirectory)
            return@runBlocking
        }

        // The non-debuggable QA process cannot be populated with run-as. Stage
        // only absent inputs and never replace a pre-existing model or recording.
        check(context.packageName.endsWith(".releasecheck"))
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val created = mutableListOf<File>()
        fun stage(file: File, name: String = file.name) {
            if (file.exists()) return
            assets.open("english-tiny/$name").use { input ->
                Files.newOutputStream(file.toPath(), StandardOpenOption.CREATE_NEW).use { output ->
                    created.add(file)
                    input.copyTo(output)
                }
            }
        }
        val createdDirectory = modelDirectory.mkdirs()
        try {
            modelFiles.forEach { stage(File(modelDirectory, it)) }
            val recording = "test-${UUID.randomUUID()}.wav"
            stage(File(context.cacheDir, recording), "speech-reference.wav")
            verifyRecognition(context, modelRoot, modelDirectory, recording)
        } finally {
            created.forEach { file -> check(file.delete() || !file.exists()) }
            if (createdDirectory) modelDirectory.delete()
        }
    }

    private suspend fun verifyRecognition(
        context: Context, modelRoot: File, modelDirectory: File, recording: String = "speech-reference.wav",
    ) {
        val preferences = context.getSharedPreferences("speech", Context.MODE_PRIVATE)
        val savedPreferences = preferences.all.toMap()
        val before = withContext(Dispatchers.IO) {
            speechEngine(modelRoot.absolutePath).use { engine ->
                assertTrue("Install the original optimized English Tiny model before this opt-in test",
                    engine.models().single { it.id == ModelId.ENGLISH_TINY }.optimized)
            }
            // Prove the real, pinned graphs/weights exist. Missing-assets
            // fallback is covered separately and must not pass this test.
            val assets = QnnEncoderAssets.prepare(context, modelDirectory)
            assertTrue(File(assets, "encoder-weights.bin").isFile)
            assertTrue(File(assets, "encoder-b136.onnx").isFile)
            modelHashes(modelDirectory)
        }
        val audio = speechTestAudio(context, recording)
        assertTrue("Use a complete public fixture with progressive speech", audio.size >= 48_000)
        val namespace = "test-${UUID.randomUUID()}"
        val ownedCache = File(context.noBackupFilesDir, "qnn-context/tests/$namespace")
        assertFalse("Use an isolated derived-cache namespace", ownedCache.exists())
        try {
            val cpu = recognize(context, audio, Backend.ONNX, namespace)
            val fallback = recognize(context, audio, Backend.QNN, namespace)
            assertNotEquals("Use a fresh isolated worker", cpu.pid, fallback.pid)
            assertEquals("Hardware failure must preserve original CPU words", cpu.final.text, fallback.final.text)
            assertEquals(Backend.ONNX, fallback.final.backend)
            assertEquals("Never claim an unconsumed HTP result", 0L, fallback.final.qnnEncoderRuns)
            assertTrue("Exercise native encoder fallback, not a missing-asset preparation shortcut",
                fallback.final.cpuEncoderRuns > 0)
            assertTrue("Explain the actual accelerator fallback", fallback.final.qnnFallbackReason.isNotBlank())
            val reasons = fallback.updates.map { it.qnnFallbackReason }.filter(String::isNotBlank)
            assertTrue("Require an actual HTP/provider/device failure, not missing assets: $reasons", reasons.any {
                it.contains("HTP", ignoreCase = true) || it.contains("NPU device", ignoreCase = true) ||
                    it.contains("QNNExecutionProvider", ignoreCase = true) || it.contains("libQnn", ignoreCase = true)
            })
            assertFalse("Asset/source validation failure must not masquerade as unsupported hardware: $reasons", reasons.any {
                it.contains("integrity", ignoreCase = true) || it.contains("bundle", ignoreCase = true) ||
                    it.contains("changed after validation", ignoreCase = true) ||
                    it.contains("encoder source model", ignoreCase = true) ||
                    it.contains("representation does not match", ignoreCase = true)
            })
            assertTrue("No partial update may falsely claim HTP", fallback.updates.all {
                it.qnnEncoderRuns == 0L && it.backend == Backend.ONNX
            })
            Log.i("FumoSpeechQnnFallback", "requested=QNN actual=${fallback.final.backend} " +
                "htpRuns=${fallback.final.qnnEncoderRuns} cpuEncoderRuns=${fallback.final.cpuEncoderRuns} " +
                "progressUpdates=${fallback.updates.count { !it.isFinal && it.text.isNotBlank() }} " +
                "reason=${fallback.final.qnnFallbackReason}")
        } finally {
            // Both workers have confirmed process death before removing only
            // this test's UUID contexts. Existing models/preferences stay put.
            if (ownedCache.exists()) assertTrue("Remove only the UUID test cache", ownedCache.deleteRecursively())
        }
        assertEquals("Do not change saved voice settings", savedPreferences, preferences.all)
        assertEquals("Do not change installed model bytes", before,
            withContext(Dispatchers.IO) { modelHashes(modelDirectory) })
    }
}
