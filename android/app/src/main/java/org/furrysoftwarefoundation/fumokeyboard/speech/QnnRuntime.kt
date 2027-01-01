package org.furrysoftwarefoundation.fumokeyboard.speech

import android.content.Context
import android.os.Trace
import android.os.Build
import android.system.Os
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.zip.CRC32
import java.util.zip.ZipFile

/** Only the DSP-side skeletons require filesystem paths; normal JNI libraries
 * retain Android's native APK mmap loading. Called on an isolated speech worker,
 * exclusively for explicit QNN discovery/inference, never keyboard/CPU startup. */
internal object QnnRuntime {
    private var prepared = false
    /** Original encoder identity and shipped representations are checked only
     * for an explicitly selected English Tiny accelerator request. */
    fun prepareEncoder(context: Context, modelDirectory: File): File {
        prepare(context)
        val assets = QnnEncoderAssets.prepare(context, modelDirectory)
        Os.setenv("FUMO_QNN_ENCODER_ASSETS", assets.absolutePath, true)
        Os.setenv("FUMO_QNN_CONTEXT_CACHE", File(context.noBackupFilesDir, "qnn-context/encoder-v1").absolutePath, true)
        Os.setenv("FUMO_QNN_DEVICE_FINGERPRINT", "${Build.FINGERPRINT}|${Build.SOC_MODEL}|${Build.HARDWARE}", true)
        return assets
    }
    private fun sha256(file: File): String = file.inputStream().use { input ->
        val hash = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(64 * 1024)
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            hash.update(buffer, 0, read)
        }
        hash.digest().joinToString("") { "%02x".format(it.toInt() and 255) }
    }

    @Synchronized
    fun prepare(context: Context) {
        if (prepared) return
        check(Build.SUPPORTED_ABIS.firstOrNull() == "arm64-v8a") { "QNN HTP requires Android ARM64" }
        Trace.beginSection("FumoQnnPrepareRuntime")
        try {
            val destination = File(context.noBackupFilesDir, "qnn-runtime/2.51.0")
            check(destination.isDirectory || destination.mkdirs()) { "Could not create QNN skeleton directory" }
            val skeleton = Regex("libQnn(?:HtpV[0-9]+|DspV66)Skel\\.so")
            val nativeDirectory = File(context.applicationInfo.nativeLibraryDir)
            val archives = listOf(context.applicationInfo.sourceDir) + context.applicationInfo.splitSourceDirs.orEmpty()
            var count = 0
            for (archive in archives) ZipFile(archive).use { zip ->
                val entries = zip.entries()
                while (entries.hasMoreElements()) {
                    val entry = entries.nextElement()
                    if (!entry.name.startsWith("lib/arm64-v8a/") || !skeleton.matches(entry.name.substringAfterLast('/'))) continue
                    count++
                    val target = File(destination, entry.name.substringAfterLast('/'))
                    val stamp = File(destination, target.name + ".crc")
                    val expectedPrefix = entry.crc.toString() + ":"
                    val recorded = if (stamp.isFile) stamp.readText() else ""
                    if (target.length() == entry.size && recorded.startsWith(expectedPrefix) &&
                        recorded.removePrefix(expectedPrefix) == sha256(target)) {
                        check(target.setReadOnly()) { "Could not protect QNN skeleton" }
                        continue
                    }
                    val temporary = File.createTempFile(target.name, ".partial", destination)
                    try {
                        val crc = CRC32()
                        val hash = MessageDigest.getInstance("SHA-256")
                        zip.getInputStream(entry).use { input -> temporary.outputStream().use { output ->
                            val buffer = ByteArray(64 * 1024)
                            while (true) {
                                val read = input.read(buffer)
                                if (read < 0) break
                                crc.update(buffer, 0, read)
                                hash.update(buffer, 0, read)
                                output.write(buffer, 0, read)
                            }
                        } }
                        check(temporary.length() == entry.size && crc.value == entry.crc) { "QNN skeleton integrity mismatch: ${target.name}" }
                        val expectedHash = hash.digest().joinToString("") { "%02x".format(it.toInt() and 255) }
                        check(sha256(temporary) == expectedHash) { "QNN skeleton write verification failed" }
                        check(temporary.setReadOnly()) { "Could not protect QNN skeleton" }
                        Files.move(temporary.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
                        val stampTemporary = File.createTempFile(stamp.name, ".partial", destination)
                        try {
                            stampTemporary.writeText(expectedPrefix + expectedHash)
                            Files.move(stampTemporary.toPath(), stamp.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
                        } finally { stampTemporary.delete() }
                    } finally { temporary.delete() }
                }
            }
            check(count > 0 || nativeDirectory.list().orEmpty().any(skeleton::matches)) { "No Qualcomm DSP skeletons packaged for this ABI" }
            val paths = listOf(destination.absolutePath, nativeDirectory.absolutePath,
                Os.getenv("ADSP_LIBRARY_PATH").orEmpty(), "/vendor/lib/rfsa/adsp", "/vendor/dsp/cdsp", "/dsp")
                .filter(String::isNotEmpty).distinct()
            Os.setenv("ADSP_LIBRARY_PATH", paths.joinToString(";"), true)
            prepared = true
        } finally { Trace.endSection() }
    }
}
