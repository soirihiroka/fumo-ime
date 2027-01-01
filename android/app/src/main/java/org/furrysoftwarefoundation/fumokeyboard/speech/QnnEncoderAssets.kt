package org.furrysoftwarefoundation.fumokeyboard.speech

import android.content.Context
import android.os.Looper
import android.os.Trace
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.io.RandomAccessFile
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.UUID
import org.json.JSONObject

/** Explicit QNN English Tiny preparation on the speech worker only. No startup IO. */
internal object QnnEncoderAssets {
    private const val ASSETS = "speech-qnn/english-tiny-v1"
    private const val SOURCE_SHA = "617e403b2aae48f2474e0b148bf835deb9510bc8692efeabfe27203959a3256e"
    private const val MANIFEST_SHA = "268788ed53705b726553fca7a6dec192a9713e68709efb010ca58900bb11732b"
    private const val RUNTIME = "1.29.0"

    /** Returns a versioned filesystem directory for native ORT external weights.
     * The caller must restrict routing to explicit QNN + the matching model,
     * and use original CPU inference for N not divisible by four or above 512. */
    fun prepare(context: Context, modelDirectory: File): File {
        check(Looper.myLooper() != Looper.getMainLooper()) { "Prepare QNN encoder assets on the speech worker" }
        Trace.beginSection("FumoQnnEncoderAssets")
        try {
            val encoder = File(modelDirectory, "encoder.ort")
            check(Files.isRegularFile(encoder.toPath(), LinkOption.NOFOLLOW_LINKS) &&
                EncoderAssetPublication.sha256(encoder) == SOURCE_SHA) { "QNN encoder source model does not match" }
            val manifestBytes = context.assets.open("$ASSETS/manifest.json").use { it.readBytes() }
            check(EncoderAssetPublication.sha256(manifestBytes) == MANIFEST_SHA) { "QNN encoder manifest integrity mismatch" }
            val manifest = JSONObject(manifestBytes.toString(Charsets.UTF_8))
            check(manifest.getString("source_sha256") == SOURCE_SHA &&
                manifest.getString("runtime") == RUNTIME &&
                manifest.getInt("validated_input_alignment") == 4) { "Unsupported QNN encoder manifest" }
            val files = mutableListOf(EncoderAssetPublication.Asset("manifest.json", manifestBytes.size.toLong(), MANIFEST_SHA))
            val weights = manifest.getJSONObject("weights")
            check(weights.getString("file") == "encoder-weights.bin")
            files += EncoderAssetPublication.Asset(weights.getString("file"), weights.getLong("bytes"), weights.getString("sha256"))
            val models = manifest.getJSONArray("models")
            val capacities = mutableSetOf<Int>()
            for (index in 0 until models.length()) {
                val model = models.getJSONObject(index)
                val capacity = model.getInt("bucket")
                check(capacities.add(capacity) && model.getString("model") == "encoder-b$capacity.onnx")
                files += EncoderAssetPublication.Asset(model.getString("model"), model.getLong("bytes"), model.getString("sha256"))
            }
            check(capacities == setOf(64, 136, 256, 512)) { "Incomplete QNN encoder bundle" }
            val root = File(context.noBackupFilesDir, ASSETS)
            return EncoderAssetPublication.publish(root, "ort-$RUNTIME-$MANIFEST_SHA", files) { name ->
                context.assets.open("$ASSETS/$name")
            }
        } finally { Trace.endSection() }
    }
}

/** Filesystem-only publication used by the worker; does not modify model files. */
internal object EncoderAssetPublication {
    data class Asset(val name: String, val bytes: Long, val sha256: String)

    fun sha256(bytes: ByteArray): String = hex(MessageDigest.getInstance("SHA-256").digest(bytes))
    fun sha256(file: File): String = file.inputStream().use { input ->
        val digest = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(64 * 1024)
        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            digest.update(buffer, 0, count)
        }
        hex(digest.digest())
    }
    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it.toInt() and 255) }

    private fun valid(directory: File, assets: List<Asset>): Boolean =
        Files.isDirectory(directory.toPath(), LinkOption.NOFOLLOW_LINKS) && assets.all { asset ->
            val file = File(directory, asset.name)
            Files.isRegularFile(file.toPath(), LinkOption.NOFOLLOW_LINKS) &&
                file.length() == asset.bytes && sha256(file) == asset.sha256
        }

    private fun removeOwnedTree(path: File) {
        if (!Files.exists(path.toPath(), LinkOption.NOFOLLOW_LINKS)) return
        // Files.walk does not follow symbolic links. Never traverse a link target.
        Files.walk(path.toPath()).use { paths ->
            paths.sorted(Comparator.reverseOrder()).forEach { Files.deleteIfExists(it) }
        }
    }

    private fun cleanOldVersions(root: File, current: String, assets: List<Asset>) {
        val ownedKey = Regex("ort-[0-9]+\\.[0-9]+\\.[0-9]+-([0-9a-f]{64})")
        if (!ownedKey.matches(current)) return
        val names = assets.map { it.name }.toSet()
        for (directory in root.listFiles().orEmpty()) {
            if (directory.name == current) continue
            val match = ownedKey.matchEntire(directory.name) ?: continue
            if (!Files.isDirectory(directory.toPath(), LinkOption.NOFOLLOW_LINKS)) continue
            val contents = directory.listFiles() ?: continue
            if (contents.map { it.name }.toSet() != names || contents.any {
                    !Files.isRegularFile(it.toPath(), LinkOption.NOFOLLOW_LINKS)
                }) continue
            try {
                // An immutable previous APK used this same dedicated root and
                // version-key contract. Unknown data is deliberately retained.
                if (sha256(File(directory, "manifest.json")) == match.groupValues[1]) {
                    removeOwnedTree(directory)
                }
            } catch (_: java.io.IOException) {
                // A stale cache must never prevent use of the verified current one.
            } catch (_: SecurityException) {
                // Preserve an inaccessible entry rather than widening cleanup.
            }
        }
    }

    @Synchronized
    fun publish(root: File, key: String, assets: List<Asset>, open: (String) -> InputStream): File {
        require(key.matches(Regex("[A-Za-z0-9._-]+")) && key != "." && key != "..")
        require(assets.isNotEmpty() && assets.map { it.name }.toSet().size == assets.size)
        assets.forEach {
            require(it.name.matches(Regex("[A-Za-z0-9_-]+\\.(?:json|bin|onnx)")) &&
                it.bytes in 1..64L * 1024 * 1024 && it.sha256.matches(Regex("[0-9a-f]{64}")))
        }
        check(root.isDirectory || root.mkdirs()) { "Could not create QNN encoder cache" }
        check(!Files.isSymbolicLink(root.toPath())) { "Invalid QNN encoder cache directory" }
        RandomAccessFile(File(root, ".publish.lock"), "rw").channel.use { channel ->
            channel.lock().use {
                val target = File(root, key)
                if (valid(target, assets)) {
                    cleanOldVersions(root, key, assets)
                    return target
                }
                val temporary = File(root, ".partial-${UUID.randomUUID()}")
                val stale = File(root, ".invalid-${UUID.randomUUID()}")
                check(temporary.mkdir()) { "Could not stage QNN encoder assets" }
                try {
                    for (asset in assets) {
                        val output = File(temporary, asset.name)
                        open(asset.name).use { input -> FileOutputStream(output).use { stream ->
                            input.copyTo(stream)
                            stream.fd.sync()
                        } }
                        check(output.length() == asset.bytes && sha256(output) == asset.sha256) {
                            "QNN encoder asset integrity mismatch: ${asset.name}"
                        }
                        check(output.setReadOnly()) { "Could not protect QNN encoder asset" }
                    }
                    check(valid(temporary, assets)) { "QNN encoder staging verification failed" }
                    if (Files.exists(target.toPath(), LinkOption.NOFOLLOW_LINKS)) {
                        Files.move(target.toPath(), stale.toPath(), StandardCopyOption.ATOMIC_MOVE)
                    }
                    // Same filesystem; unsupported atomic rename fails without
                    // publishing a partial directory or changing source models.
                    Files.move(temporary.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE)
                    check(valid(target, assets)) { "QNN encoder publication verification failed" }
                    cleanOldVersions(root, key, assets)
                    return target
                } finally {
                    removeOwnedTree(temporary)
                    removeOwnedTree(stale)
                }
            }
        }
    }
}
