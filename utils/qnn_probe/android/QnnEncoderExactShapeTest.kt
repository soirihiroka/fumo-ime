package org.furrysoftwarefoundation.fumokeyboard

import android.os.SystemClock
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import com.sun.jna.Function
import com.sun.jna.Memory
import com.sun.jna.Native
import com.sun.jna.NativeLibrary
import com.sun.jna.Pointer
import com.sun.jna.StringArray
import com.sun.jna.ptr.LongByReference
import com.sun.jna.ptr.IntByReference
import com.sun.jna.ptr.PointerByReference
import org.furrysoftwarefoundation.fumokeyboard.speech.QnnRuntime
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.security.MessageDigest
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Dev-only, exact-shape original encoder diagnostic; never patches the STT pipeline. */
class QnnEncoderExactShapeTest {
    @Test fun sameWeightExactShapeOnnxExecutesOnHtp() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        check(context.packageName == "org.furrysoftwarefoundation.fumokeyboard.qnnprobe") { "Run only in the isolated probe package" }
        val prepareStart = SystemClock.elapsedRealtimeNanos()
        QnnRuntime.prepare(context)
        val prepareNs = SystemClock.elapsedRealtimeNanos() - prepareStart
        val directory = File(context.cacheDir, "onnx-encoder-exact-136")
        val manifest = JSONObject(File(directory, "manifest.json").readText())
        val bucketed = manifest.has("validFrames")
        val pathModel = manifest.optBoolean("loadFromPath")
        val externalFiles = manifest.optJSONArray("externalFiles")?.let { array ->
            require(array.length() <= 8)
            List(array.length()) { array.getString(it).also { name ->
                require(name.matches(Regex("[a-zA-Z0-9_-]+\\.bin")))
            } }
        }.orEmpty()
        fun sha(file: File) = file.inputStream().use { input ->
            val h = MessageDigest.getInstance("SHA-256"); val bytes = ByteArray(65536)
            while (true) { val n = input.read(bytes); if (n < 0) break; h.update(bytes, 0, n) }
            h.digest().joinToString("") { "%02x".format(it.toInt() and 255) }
        }
        for (name in listOf("encoder.onnx", "features.f32", "expected.f32") +
            (if (bucketed) listOf("original-features.f32") else emptyList()) + externalFiles)
            assertEquals(name, manifest.getJSONObject("files").getString(name), sha(File(directory, name)))
        val original = File(context.noBackupFilesDir, "speech-models/moonshine-streaming-tiny/encoder.ort")
        assertEquals(manifest.getString("sourceSha256"), sha(original))
        val frames = manifest.getInt("frames")
        val validFrames = if (bucketed) manifest.getInt("validFrames") else frames
        require(validFrames in 1..frames)
        val maskInput = if (bucketed) manifest.getString("validFramesInputName") else null
        val features = File(directory, "features.f32").readBytes()
        val originalFeatures = if (bucketed) File(directory, "original-features.f32").readBytes() else features
        val count = frames * 320
        assertEquals(count * 4, features.size)
        assertEquals(validFrames * 320 * 4, originalFeatures.size)
        assertEquals(validFrames * 320 * 4L, File(directory, "expected.f32").length())
        if (bucketed) {
            assertTrue("Bucket prefix must be the byte-exact original window",
                features.copyOf(originalFeatures.size).contentEquals(originalFeatures))
            assertTrue("Diagnostic padding must be explicitly zero",
                (originalFeatures.size until features.size).all { features[it] == 0.toByte() })
        }
        val reports = File(directory, "run-${SystemClock.elapsedRealtimeNanos()}").apply { mkdirs() }
        val cacheModel = if (InstrumentationRegistry.getArguments().getString("qnnContextCache") == "true")
            File(reports, "context/model_ctx.onnx").apply { parentFile?.mkdirs() } else null
        val existingContext = InstrumentationRegistry.getArguments().getString("qnnLoadContext")?.let { path ->
            File(path).canonicalFile.also { file ->
                require(file.toPath().startsWith(context.cacheDir.canonicalFile.toPath()))
                assertEquals(InstrumentationRegistry.getArguments().getString("qnnContextSha256"), sha(file))
            }
        }
        fun save(name: String, values: FloatArray) {
            val buffer = ByteBuffer.allocate(values.size * 4).order(ByteOrder.LITTLE_ENDIAN)
            buffer.asFloatBuffer().put(values); File(reports, name).writeBytes(buffer.array())
        }
        val epOptions = linkedMapOf<String, String>()
        InstrumentationRegistry.getArguments().getString("qnnFp16")?.let {
            require(it == "0" || it == "1"); epOptions["enable_htp_fp16_precision"] = it
        }
        InstrumentationRegistry.getArguments().getString("qnnCpuOps")?.let { names ->
            val map = JSONObject()
            names.split(',').forEach { name -> require(name.matches(Regex("[A-Za-z0-9_]+"))); map.put(name, "cpu") }
            val affinity = File(reports, "affinity.json")
            affinity.writeText(JSONObject().put("op_type", map).toString())
            epOptions["op_affinity"] = affinity.absolutePath
        }
        var assignments = Pair(0L, 0L)
        val apiStart = SystemClock.elapsedRealtimeNanos()
        Ort(epOptions).use { api ->
            val apiInitNs = SystemClock.elapsedRealtimeNanos() - apiStart
            val cpuLoadStart = SystemClock.elapsedRealtimeNanos()
            val baseline = api.session(original, "ORT")
            val cpuSessionNs = SystemClock.elapsedRealtimeNanos() - cpuLoadStart
            val representationLoadStart = SystemClock.elapsedRealtimeNanos()
            val representation = api.session(File(directory, "encoder.onnx"), "ONNX", loadFromPath = pathModel)
            val representationSessionNs = SystemClock.elapsedRealtimeNanos() - representationLoadStart
            val a = api.run(baseline, originalFeatures, validFrames, manifest.getString("inputName"), manifest.getString("outputName"))
            val b = api.run(representation, features, frames, manifest.getString("inputName"), manifest.getString("outputName"), maskInput, validFrames)
                .copyOf(validFrames * 320)
            val cpuComparison = compare(a, b)
            save("cpu-output.f32", a)
            save("cpu-representation-output.f32", b)
            if (bucketed) {
                // Changing the physical reduction width can change FP32 SIMD
                // reduction order. This is a CPU-equivalence gate, never an
                // adjustment of recognition inputs or outputs. Exact-N format
                // conversion/quantized-op expansion still requires bit identity.
                assertTrue("Bucket CPU valid-prefix error exceeds 1e-5: $cpuComparison",
                    cpuComparison.getDouble("maxAbs") <= 1e-5)
            } else assertTrue("Exact-N ONNX representation must preserve original CPU bits", a.contentEquals(b))
            Log.i("FumoQnnEncoder", "original CPU vs same-weight ONNX valid prefix: comparison=$cpuComparison validFrames=$validFrames bucketFrames=$frames")
            val compatibilityStart = SystemClock.elapsedRealtimeNanos()
            val existingCompatibility = existingContext?.let { api.compatibility(it) }
            if (existingCompatibility != null) assertTrue("Cached model must be officially supported",
                existingCompatibility.getInt("status") in 1..2)
            val compatibilityNs = SystemClock.elapsedRealtimeNanos() - compatibilityStart
            val qnnLoadStart = SystemClock.elapsedRealtimeNanos()
            val qnn = api.session(existingContext ?: File(directory, "encoder.onnx"), "ONNX", File(reports, "ort"),
                pathModel || existingContext != null, cacheModel)
            val qnnSessionNs = SystemClock.elapsedRealtimeNanos() - qnnLoadStart
            assignments = api.assignments(qnn)
            assertTrue("No QNN-assigned encoder operators", assignments.first > 0)
            val durations = ArrayList<Long>()
            var maximumError = 0f
            var squaredError = 0.0; var squaredReference = 0.0
            var firstOutput: FloatArray? = null
            var maskReuse: JSONObject? = null
            repeat(4) { run ->
                val start = SystemClock.elapsedRealtimeNanos()
                val full = api.run(qnn, features, frames, manifest.getString("inputName"), manifest.getString("outputName"), maskInput, validFrames)
                val actual = full.copyOf(validFrames * 320)
                durations += SystemClock.elapsedRealtimeNanos() - start
                for (i in actual.indices) {
                    assertTrue("Nonfinite NPU output", actual[i].isFinite())
                    maximumError = maxOf(maximumError, kotlin.math.abs(a[i] - actual[i]))
                    if (run == 0) {
                        val difference = a[i].toDouble() - actual[i].toDouble()
                        squaredError += difference * difference
                        squaredReference += a[i].toDouble() * a[i].toDouble()
                    }
                }
                if (run == 0) {
                    firstOutput = actual
                    save("qnn-output.f32", actual)
                    if (bucketed) save("qnn-full-output.f32", full)
                }
            }
            if (bucketed && validFrames > 4) {
                // Exercise a different runtime mask on the SAME live compiled
                // bucket, then restore N. This is a general cache correctness
                // check, separate from the real-window transcript replay.
                val shorter = validFrames - 4
                require(shorter > 0 && shorter % 4 == 0)
                val shortCpu = api.run(baseline, originalFeatures.copyOf(shorter * 320 * 4), shorter,
                    manifest.getString("inputName"), manifest.getString("outputName"))
                val shortRepresentation = api.run(representation, features, frames,
                    manifest.getString("inputName"), manifest.getString("outputName"), maskInput, shorter).copyOf(shorter * 320)
                save("cpu-reused-mask-output.f32", shortCpu)
                save("cpu-bucket-reused-mask-output.f32", shortRepresentation)
                val shortComparison = compare(shortCpu, shortRepresentation)
                assertTrue("Reused CPU bucket valid-prefix error exceeds 1e-5: $shortComparison",
                    shortComparison.getDouble("maxAbs") <= 1e-5)
                val shortQnn = api.run(qnn, features, frames, manifest.getString("inputName"),
                    manifest.getString("outputName"), maskInput, shorter).copyOf(shorter * 320)
                assertTrue(shortQnn.all { it.isFinite() })
                val restored = api.run(qnn, features, frames, manifest.getString("inputName"),
                    manifest.getString("outputName"), maskInput, validFrames).copyOf(validFrames * 320)
                assertTrue("Restoring the runtime mask must reproduce the first HTP output",
                    requireNotNull(firstOutput).contentEquals(restored))
                save("qnn-reused-mask-output.f32", shortQnn)
                maskReuse = JSONObject().put("validFrames", shorter).put("sameSession", true)
                    .put("cpuRepresentationBitExact", shortComparison.getBoolean("bitEqual"))
                    .put("cpuRepresentationComparison", shortComparison).put("restoredOutputBitExact", true)
                    .put("changedPrefix", !shortQnn.contentEquals(requireNotNull(firstOutput).copyOf(shorter * 320)))
            }
            val cpuTimes = List(4) {
                val start = SystemClock.elapsedRealtimeNanos()
                api.run(baseline, originalFeatures, validFrames, manifest.getString("inputName"), manifest.getString("outputName"))
                SystemClock.elapsedRealtimeNanos() - start
            }
            var cacheProof: JSONObject? = null
            if (cacheModel != null) {
                assertTrue("QNN did not publish an EP context model", cacheModel.isFile)
                val compatibility = api.compatibility(cacheModel)
                File(reports, "cache-compatibility.json").writeText(compatibility.toString(2))
                assertTrue("Persistent reuse requires official supported compatibility",
                    compatibility.getInt("status") in 1..2)
                val weights = File(directory, "encoder-weights.bin")
                if (weights.isFile) weights.copyTo(File(cacheModel.parentFile, weights.name))
                val reloadStart = SystemClock.elapsedRealtimeNanos()
                val cached = api.session(cacheModel, "ONNX", File(reports, "ort-cached"), true)
                val reloadNs = SystemClock.elapsedRealtimeNanos() - reloadStart
                val runStart = SystemClock.elapsedRealtimeNanos()
                val actual = api.run(cached, features, frames, manifest.getString("inputName"),
                    manifest.getString("outputName"), maskInput, validFrames).copyOf(validFrames * 320)
                val runNs = SystemClock.elapsedRealtimeNanos() - runStart
                assertTrue("Cached compiled context must preserve HTP output bits", requireNotNull(firstOutput).contentEquals(actual))
                save("qnn-cached-output.f32", actual)
                cacheProof = JSONObject().put("reloadNs", reloadNs).put("runNs", runNs)
                    .put("compatibility", compatibility).put("outputBitExact", true)
            }
            val relativeL2 = if (squaredReference > 0) kotlin.math.sqrt(squaredError / squaredReference) else null
            Log.i("FumoQnnEncoder", "encoder ONLY frames=$frames qnnNodes=${assignments.first} cpuNodes=${assignments.second} " +
                "qnnNs=$durations cpuNs=$cpuTimes maxAbs=$maximumError rms=${kotlin.math.sqrt(squaredError / a.size)} " +
                "relativeL2=$relativeL2 reports=${reports.absolutePath}")
            File(reports, "result.json").writeText(JSONObject().put("frames", frames).put("qnnNodes", assignments.first)
                .put("validFrames", validFrames).put("maskedBucket", bucketed)
                .put("loadFromPath", pathModel).put("externalFiles", JSONArray(externalFiles))
                .put("processPid", android.os.Process.myPid())
                .put("existingContext", existingContext?.absolutePath ?: JSONObject.NULL)
                .put("existingContextSha256", existingContext?.let(::sha) ?: JSONObject.NULL)
                .put("existingContextCompatibility", existingCompatibility ?: JSONObject.NULL)
                .put("compatibilityCheckNs", compatibilityNs)
                .put("prepareNs", prepareNs).put("apiInitNs", apiInitNs)
                .put("cpuSessionNs", cpuSessionNs).put("representationSessionNs", representationSessionNs)
                .put("qnnSessionNs", qnnSessionNs)
                .put("cpuNodes", assignments.second).put("qnnNs", JSONArray(durations)).put("cpuNs", JSONArray(cpuTimes))
                .put("maxAbs", maximumError.toDouble()).put("rms", kotlin.math.sqrt(squaredError / a.size))
                .put("relativeL2", relativeL2 ?: JSONObject.NULL)
                .put("modelSha256", manifest.getJSONObject("files").getString("encoder.onnx"))
                .put("featuresSha256", manifest.getJSONObject("files").getString("features.f32"))
                .put("originalFeaturesSha256", manifest.getJSONObject("files").getString(
                    if (bucketed) "original-features.f32" else "features.f32"))
                .put("providerOptions", JSONObject(epOptions))
                .put("runtimeMaskReuse", maskReuse ?: JSONObject.NULL)
                .put("contextCacheProof", cacheProof ?: JSONObject.NULL)
                .put("cpuRepresentationBitExact", cpuComparison.getBoolean("bitEqual"))
                .put("cpuRepresentationComparison", cpuComparison)
                .put("cpuEquivalenceMaxAbsLimit", if (bucketed) 1e-5 else 0.0).toString(2))
        }
        var executed = 0
        for (file in reports.listFiles().orEmpty().filter { it.extension == "json" && it.name.startsWith("ort") }) {
            val events = JSONArray(file.readText())
            for (i in 0 until events.length()) {
                val event = events.optJSONObject(i) ?: continue
                if (event.optString("cat") == "Node" && event.optJSONObject("args")?.optString("provider") == "QNNExecutionProvider") executed++
            }
        }
        Log.i("FumoQnnEncoder", "actual QNN encoder execution events=$executed assigned=${assignments.first}")
        assertTrue("Assignment alone is insufficient: require real QNN execution", executed > 0)
    }

    @Test fun alignedBucketCpuDomainPreservesOriginalEncoder() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        check(context.packageName == "org.furrysoftwarefoundation.fumokeyboard.qnnprobe")
        val directory = File(context.cacheDir, "onnx-encoder-exact-136")
        val manifest = JSONObject(File(directory, "manifest.json").readText())
        val files = manifest.getJSONObject("files")
        fun hash(file: File): String = file.inputStream().use { input ->
            val digest = MessageDigest.getInstance("SHA-256"); val buffer = ByteArray(65536)
            while (true) { val n = input.read(buffer); if (n < 0) break; digest.update(buffer, 0, n) }
            digest.digest().joinToString("") { "%02x".format(it.toInt() and 255) }
        }
        for (name in files.keys()) {
            require(File(name).name == name && name.matches(Regex("[a-zA-Z0-9_-]+\\.(onnx|bin|f32)")))
            assertEquals(name, files.getString(name), hash(File(directory, name)))
        }
        val original = File(context.noBackupFilesDir, "speech-models/moonshine-streaming-tiny/encoder.ort")
        assertEquals(manifest.getString("sourceSha256"), hash(original))
        val reports = File(directory, "run-${SystemClock.elapsedRealtimeNanos()}").apply { mkdirs() }
        val cases = JSONArray()
        val sweep = manifest.getJSONObject("cpuSweep")
        var expectedCases = 0
        fun record(passed: Boolean) {
            File(reports, "result.json").writeText(JSONObject().put("cpuSweepPassed", passed)
                .put("cases", cases).put("expectedCases", expectedCases)
                .put("maxAbsLimit", 1e-5).put("sourceSha256", manifest.getString("sourceSha256"))
                .put("scope", "CPU-only aligned shape-domain equivalence; no HTP execution or speed claim").toString(2))
        }
        fun save(name: String, values: FloatArray) {
            val buffer = ByteBuffer.allocate(values.size * 4).order(ByteOrder.LITTLE_ENDIAN)
            buffer.asFloatBuffer().put(values); File(reports, name).writeBytes(buffer.array())
        }
        Ort(emptyMap()).use { api ->
            val baseline = api.session(original, "ORT")
            val graphs = sweep.getJSONArray("graphs")
            val sessions = (0 until graphs.length()).associate { index ->
                val graph = graphs.getJSONObject(index)
                graph.getInt("frames") to api.session(File(directory, graph.getString("file")), "ONNX", loadFromPath = true)
            }.toSortedMap()
            assertEquals(listOf(64, 136, 256, 512), sessions.keys.toList())
            val datasets = sweep.getJSONArray("datasets")
            for (i in 0 until datasets.length()) expectedCases += datasets.getJSONObject(i).getInt("frames") / 4
            for (i in 0 until datasets.length()) {
                val dataset = datasets.getJSONObject(i)
                val sourceFrames = dataset.getInt("frames")
                require(sourceFrames in 4..512 && sourceFrames % 4 == 0)
                val data = File(directory, dataset.getString("file")).readBytes()
                assertEquals(sourceFrames * 320 * 4, data.size)
                for (n in 4..sourceFrames step 4) {
                    val bucket = sessions.keys.first { it >= n }
                    // Retain nonzero future rows as poison; masks must exclude
                    // them rather than relying on an all-zero input tail.
                    val padded = data.copyOf(bucket * 320 * 4)
                    val a = api.run(baseline, data.copyOf(n * 320 * 4), n, "features", "encoded")
                    val b = api.run(sessions.getValue(bucket), padded, bucket, "features", "encoded", "fumo_valid_frames", n)
                        .copyOf(n * 320)
                    val difference = compare(a, b)
                    cases.put(JSONObject().put("dataset", dataset.getString("name")).put("N", n).put("B", bucket)
                        .put("comparison", difference))
                    if (difference.getDouble("maxAbs") > 1e-5) {
                        save("failed-original-n$n.f32", a); save("failed-bucket-n$n.f32", b)
                        record(false)
                        fail("Aligned CPU-domain failure ${dataset.getString("name")} N=$n B=$bucket: $difference")
                    }
                }
            }
        }
        assertEquals(expectedCases, cases.length())
        record(true)
        Log.i("FumoQnnEncoder", "CPU-only aligned shape domain passed ${cases.length()} cases reports=${reports.absolutePath}")
    }

    private fun compare(expected: FloatArray, actual: FloatArray): JSONObject {
        assertEquals(expected.size, actual.size)
        var maximum = 0.0; var squared = 0.0; var reference = 0.0
        for (i in expected.indices) {
            assertTrue("Nonfinite CPU reference", expected[i].isFinite())
            assertTrue("Nonfinite CPU representation", actual[i].isFinite())
            val delta = expected[i].toDouble() - actual[i].toDouble()
            maximum = maxOf(maximum, kotlin.math.abs(delta)); squared += delta * delta
            reference += expected[i].toDouble() * expected[i].toDouble()
        }
        return JSONObject().put("bitEqual", expected.contentEquals(actual)).put("maxAbs", maximum)
            .put("rms", kotlin.math.sqrt(squared / expected.size))
            .put("relativeL2", if (reference > 0) kotlin.math.sqrt(squared / reference) else JSONObject.NULL)
    }

    /** Slot offsets are offsetof(OrtApi, field)/sizeof(void*) from the official
     * ORT 1.29.0 Maven AAR headers. API29 is checked before accessing the table. */
    private class Ort(private val epOptions: Map<String, String>) : AutoCloseable {
        private val library = NativeLibrary.getInstance("onnxruntime")
        private val base = requireNotNull(library.getFunction("OrtGetApiBase").invokePointer(emptyArray()))
        private val table = requireNotNull(Function.getFunction(base.getPointer(0)).invokePointer(arrayOf(29)))
        private val owned = ArrayList<Pair<Int, Pointer>>()
        private val backing = ArrayList<Memory>()
        private val environment = handle(92) { check(3, 2, "FumoQnnExactEncoder", it) }
        private var selectedQnnDevice: Pointer? = null
        init { check(6, environment) }
        private fun function(slot: Int) = Function.getFunction(table.getPointer(slot.toLong() * Native.POINTER_SIZE))
        private fun check(slot: Int, vararg arguments: Any?) {
            val status = function(slot).invokePointer(arguments)
            if (status != null) {
                val text = function(2).invokePointer(arrayOf(status))?.getString(0) ?: "ORT error"
                function(93).invokeVoid(arrayOf(status)); error(text)
            }
        }
        private fun handle(release: Int, create: (PointerByReference) -> Unit): Pointer {
            val out = PointerByReference(); create(out)
            return requireNotNull(out.value).also { owned += release to it }
        }
        private fun qnnDevice(): Pointer = selectedQnnDevice ?: run {
            check(301, environment, "QNNExecutionProvider", "libonnxruntime_providers_qnn.so")
            val out = PointerByReference(); val count = LongByReference()
            check(303, environment, out, count)
            (0 until count.value.toInt()).map { requireNotNull(out.value).getPointer(it.toLong() * Native.POINTER_SIZE) }
                .first { p -> function(312).invokePointer(arrayOf(p))?.getString(0) == "QNNExecutionProvider" &&
                    function(307).invokeInt(arrayOf(function(316).invokePointer(arrayOf(p)))) == 2 }
                .also { selectedQnnDevice = it }
        }
        fun session(file: File, format: String, profile: File? = null, loadFromPath: Boolean = false,
                    cacheModel: File? = null): Pointer {
            val options = handle(100) { check(10, it) }
            check(23, options, 0)
            check(24, options, 1)
            check(130, options, "session.load_model_format", format)
            if (profile != null) {
                val device = qnnDevice()
                val devices = Memory(Native.POINTER_SIZE.toLong()).apply { setPointer(0, device) }
                // Diagnostic knobs never override the real HTP backend path.
                val settings = linkedMapOf("backend_path" to "libQnnHtp.so", "htp_performance_mode" to "burst").apply { putAll(epOptions) }
                val keys = StringArray(settings.keys.toTypedArray())
                val values = StringArray(settings.values.toTypedArray())
                check(304, options, environment, devices, 1L, keys, values, settings.size.toLong())
                check(130, options, "session.record_ep_graph_assignment_info", "1")
                check(14, options, profile.absolutePath)
            }
            if (cacheModel != null) {
                check(130, options, "ep.context_enable", "1")
                check(130, options, "ep.context_file_path", cacheModel.absolutePath)
                check(130, options, "ep.context_embed_mode", "0")
            }
            if (loadFromPath) return handle(95) { check(7, environment, file.absolutePath, options, it) }
            val data = file.readBytes()
            val memory = Memory(data.size.toLong()).apply { write(0, data, 0, data.size) }
            backing += memory
            return handle(95) { check(8, environment, memory, data.size.toLong(), options, it) }
        }
        fun compatibility(file: File): JSONObject {
            val allocator = PointerByReference(); check(78, allocator)
            val info = PointerByReference()
            check(404, file.absolutePath, "QNNExecutionProvider", allocator.value, info)
            val text = info.value?.getString(0)
            val status = IntByReference(0)
            try {
                if (text != null) {
                    val devices = Memory(Native.POINTER_SIZE.toLong())
                    try {
                        devices.setPointer(0, qnnDevice())
                        check(388, devices, 1L, text, status)
                    } finally { devices.close() }
                }
                return JSONObject().put("info", text ?: JSONObject.NULL).put("status", status.value)
            } finally { info.value?.let { check(76, allocator.value, it) } }
        }
        fun assignments(session: Pointer): Pair<Long, Long> {
            val out = PointerByReference(); val count = LongByReference()
            check(407, session, out, count)
            var qnn = 0L; var cpu = 0L
            repeat(count.value.toInt()) { i ->
                val subgraph = requireNotNull(out.value).getPointer(i.toLong() * Native.POINTER_SIZE)
                val name = PointerByReference(); val nodes = PointerByReference(); val size = LongByReference()
                check(408, subgraph, name); check(409, subgraph, nodes, size)
                if (name.value?.getString(0) == "QNNExecutionProvider") qnn += size.value else cpu += size.value
            }
            return qnn to cpu
        }
        fun run(session: Pointer, bytes: ByteArray, frames: Int, inputName: String, outputName: String,
                validFramesInput: String? = null, validFrames: Int = frames): FloatArray {
            val memory = Memory(bytes.size.toLong()).apply { write(0, bytes, 0, bytes.size) }
            val info = PointerByReference(); check(69, 1, 0, info)
            var input: Pointer? = null; var output: Pointer? = null
            var mask: Pointer? = null
            val scalar = Memory(8).apply { setLong(0, validFrames.toLong()) }
            val shape = Memory(24).apply { setLong(0, 1); setLong(8, frames.toLong()); setLong(16, 320) }
            val inputCount = if (validFramesInput == null) 1 else 2
            val inputs = Memory(inputCount * Native.POINTER_SIZE.toLong())
            val outputs = Memory(Native.POINTER_SIZE.toLong()).apply { clear() }
            try {
                val value = PointerByReference(); check(49, info.value, memory, bytes.size.toLong(), shape, 3L, 1, value)
                input = value.value
                inputs.setPointer(0, input)
                if (validFramesInput != null) {
                    val scalarValue = PointerByReference()
                    check(49, info.value, scalar, 8L, shape, 0L, 7, scalarValue)
                    mask = scalarValue.value; inputs.setPointer(Native.POINTER_SIZE.toLong(), mask)
                }
                val names = if (validFramesInput == null) arrayOf(inputName) else arrayOf(inputName, validFramesInput)
                check(9, session, null, StringArray(names), inputs, inputCount.toLong(), StringArray(arrayOf(outputName)), 1L, outputs)
                output = outputs.getPointer(0)
                val data = PointerByReference(); check(51, output, data)
                return requireNotNull(data.value).getFloatArray(0, frames * 320)
            } finally {
                output?.let { function(96).invokeVoid(arrayOf(it)) }
                input?.let { function(96).invokeVoid(arrayOf(it)) }
                mask?.let { function(96).invokeVoid(arrayOf(it)) }
                info.value?.let { function(94).invokeVoid(arrayOf(it)) }
                outputs.close(); inputs.close(); shape.close(); scalar.close(); memory.close()
            }
        }
        override fun close() {
            owned.asReversed().forEach { (slot, pointer) -> function(slot).invokeVoid(arrayOf(pointer)) }
            backing.forEach(Memory::close)
        }
    }
}
