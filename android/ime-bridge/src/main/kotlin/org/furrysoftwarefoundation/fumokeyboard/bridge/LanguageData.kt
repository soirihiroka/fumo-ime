package org.furrysoftwarefoundation.fumokeyboard.bridge

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.system.Os
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URI
import java.nio.channels.FileChannel
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.nio.file.StandardOpenOption
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.Executors
import java.util.zip.GZIPInputStream
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONObject

/** Immutable language resources, independent of keyboard rendering and startup.
 * Only selected languages are requested. Downloaded objects retain their original
 * bytes, are verified before publication, and remain usable entirely offline. */
object LanguageData {
    data class State(val id: String, val received: Long, val total: Long, val ready: Boolean, val error: String? = null)
    data class Installation(val changed: Boolean, val token: String)
    private data class Entry(val sha: String, val size: Long, val gzipSha: String, val gzipSize: Long, val url: String)
    private data class Pack(val id: String, val revision: String, val bytes: Long, val downloadBytes: Long, val files: List<Entry>)
    private var catalog: Map<String, Pack>? = null
    private val executor = Executors.newFixedThreadPool(2) { task ->
        Thread({ android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND); task.run() }, "FumoLanguageData")
    }
    private val main = Handler(Looper.getMainLooper())
    private val pending = mutableMapOf<String, MutableList<(Result<Installation>) -> Unit>>()
    private val verified = mutableMapOf<String, String>()
    private val mutableStates = MutableStateFlow<Map<String, State>>(emptyMap())
    val states = mutableStates.asStateFlow()
    private const val ORIGIN = "https://fumoime.pages.dev/"
    private val hashPattern = Regex("[0-9a-f]{64}")
    private fun directory(context: Context) = File(
        context.createDeviceProtectedStorageContext().noBackupFilesDir, "language-data/v1")

    fun id(locale: String): String {
        val parsed = Locale.forLanguageTag(locale.replace('_', '-'))
        return when {
            parsed.language == "pt" && parsed.country == "PT" -> "pt-PT"
            parsed.language == "no" -> "nb"
            else -> parsed.language
        }
    }

    @Synchronized
    fun prepare(context: Context): File {
        val directory = directory(context)
        // This is only configuration. No dictionaries are opened or downloaded
        // on the UI/render thread, and no language is implicitly selected here.
        Os.setenv("FUMO_LANGUAGE_DATA", directory.absolutePath, true)
        return directory
    }

    @Synchronized
    private fun packs(context: Context): Map<String, Pack> {
        catalog?.let { return it }
        val json = context.assets.open("catalog.json").bufferedReader().use { JSONObject(it.readText()) }
        check(json.getInt("schema_version") == 1) { "Unsupported language catalog" }
        val list = json.getJSONArray("packs")
        val result = (0 until list.length()).map { index ->
            val pack = list.getJSONObject(index)
            val packId = pack.getString("id")
            check(packId.matches(Regex("[a-z]{2}(?:-PT)?")))
            val revision = pack.getString("revision").also { check(hashPattern.matches(it)) }
            val files = pack.getJSONArray("files")
            val entries = (0 until files.length()).map { position ->
                val file = files.getJSONObject(position)
                val sha = file.getString("sha256").also { check(hashPattern.matches(it)) }
                val gzipSha = file.getString("gzip_sha256").also { check(hashPattern.matches(it)) }
                val path = file.getString("url")
                check(path == "language-data/v1/$sha.gz") { "Unexpected language object URL" }
                Entry(sha, file.getLong("bytes"), gzipSha, file.getLong("gzip_bytes"), path).also {
                    check(it.size in 1..256L * 1024 * 1024 && it.gzipSize in 1..25L * 1024 * 1024)
                }
            }
            check(entries.isNotEmpty() && entries.map { it.sha }.distinct().size == entries.size)
            Pack(packId, revision, pack.getLong("bytes"), pack.getLong("download_bytes"), entries).also {
                check(it.bytes == entries.sumOf(Entry::size) && it.downloadBytes == entries.sumOf(Entry::gzipSize))
            }
        }.associateBy(Pack::id)
        check(result.size == list.length())
        catalog = result
        return result
    }

    fun downloadBytes(context: Context, locale: String): Long {
        val pack = requireNotNull(packs(context)[id(locale)])
        if (installed(context, locale)) return 0
        return pack.files.sumOf { entry ->
            val path = "bundled/" + entry.url.removeSuffix(".gz") + ".pack"
            try {
                context.assets.openFd(path).use { 0L }
            } catch (_: java.io.FileNotFoundException) {
                entry.gzipSize
            }
        }
    }

    /** Cheap readiness observation; full content verification happens on the
     * installation worker and again when native code first maps an object. */
    fun installed(context: Context, locale: String): Boolean {
        val pack = packs(context)[id(locale)] ?: return false
        val root = directory(context)
        val receipt = File(root, "packs/${pack.id}.ready")
        return receipt.isFile && receipt.readText() == pack.revision + "\n" && pack.files.all {
            val file = File(root, "objects/${it.sha}")
            file.isFile && !Files.isSymbolicLink(file.toPath()) && file.length() == it.size
        }
    }

    private fun state(pack: Pack, received: Long, ready: Boolean = false, error: String? = null) {
        mutableStates.update { it + (pack.id to State(pack.id, received, pack.downloadBytes, ready, error)) }
    }

    private fun stamp(root: File, pack: Pack): String? {
        val receipt = File(root, "packs/${pack.id}.ready")
        if (!receipt.isFile || Files.isSymbolicLink(receipt.toPath()) || receipt.readText() != pack.revision + "\n") return null
        val signature = StringBuilder().append(receipt.lastModified())
        for (entry in pack.files) {
            val objectFile = File(root, "objects/${entry.sha}")
            if (!objectFile.isFile || Files.isSymbolicLink(objectFile.toPath()) || objectFile.length() != entry.size) return null
            signature.append(':').append(objectFile.lastModified()).append(':').append(objectFile.length())
        }
        return signature.toString()
    }

    /** Never waits for network or disk verification on the caller's thread. */
    fun request(context: Context, locale: String, callback: (Result<Installation>) -> Unit = {}) {
        val app = context.applicationContext
        val packId = directory(app).absolutePath + ":" + id(locale)
        synchronized(pending) {
            pending[packId]?.let { it += callback; return }
            pending[packId] = mutableListOf(callback)
        }
        executor.execute {
            val result = runCatching { ensure(app, locale) }
            val callbacks = synchronized(pending) { pending.remove(packId).orEmpty().toList() }
            main.post { callbacks.forEach { it(result) } }
        }
    }

    /** Settings may await this on an IO coroutine before enabling a new language. */
    fun ensure(context: Context, locale: String, checkCancelled: () -> Unit = {}): Installation {
        check(Looper.myLooper() != Looper.getMainLooper()) { "Language installation requires an IO worker" }
        val pack = requireNotNull(packs(context)[id(locale)]) { "Unsupported language: $locale" }
        val root = directory(context)
        val key = root.absolutePath + ":" + pack.revision
        val observed = stamp(root, pack)
        synchronized(verified) {
            if (observed != null && verified[key] == observed)
                return Installation(false, pack.revision + ":" + observed)
        }
        Files.createDirectories(File(root, "objects").toPath())
        Files.createDirectories(File(root, "packs").toPath())
        val lockFile = File(root, "packs/${pack.id}.lock")
        FileChannel.open(lockFile.toPath(), StandardOpenOption.CREATE, StandardOpenOption.WRITE).use { channel ->
            // Process-local installs of one language are deduplicated above;
            // settings and the keyboard can still meet here, in which case a
            // JVM monitor avoids FileLock's overlapping-lock exception.
            synchronized(pack.id.intern()) { channel.lock().use {
                checkCancelled()
                val receipt = File(root, "packs/${pack.id}.ready")
                val receiptMatches = receipt.isFile && receipt.readText() == pack.revision + "\n"
                var changed = !receiptMatches
                var received = 0L
                val staging = File(root, "staging/${pack.id}")
                check(!Files.isSymbolicLink(staging.toPath())) { "Invalid language staging directory" }
                // This pack's cross-process lease excludes live installers.
                // Retire only its own abandoned files after a killed download.
                if (staging.exists()) check(staging.deleteRecursively()) { "Could not retire old language download" }
                check(staging.mkdirs()) { "Could not create language staging directory" }
                try {
                    for (entry in pack.files) {
                        checkCancelled()
                        val target = File(root, "objects/${entry.sha}")
                        if (!valid(target, entry)) {
                            changed = true
                            // An incomplete old receipt must not advertise a
                            // half-repaired pack to another decoder process.
                            receipt.delete()
                            state(pack, received)
                            download(context, staging, target, entry, checkCancelled) { bytes -> state(pack, received + bytes) }
                        }
                        received += entry.gzipSize
                    }
                    val temporary = File.createTempFile("${pack.id}-", ".ready.partial", File(root, "packs"))
                    try {
                        FileOutputStream(temporary).use { it.write((pack.revision + "\n").toByteArray()); it.fd.sync() }
                        temporary.setReadOnly()
                        Files.move(temporary.toPath(), receipt.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
                    } finally { temporary.delete() }
                    val installed = requireNotNull(stamp(root, pack))
                    synchronized(verified) { verified[key] = installed }
                    state(pack, pack.downloadBytes, ready = true)
                    return Installation(changed, pack.revision + ":" + installed)
                } catch (error: Exception) {
                    state(pack, received, error = error.message ?: "Language download failed")
                    throw error
                } finally {
                    staging.deleteRecursively()
                }
            } }
        }
    }

    private fun valid(file: File, entry: Entry): Boolean {
        if (!file.isFile || Files.isSymbolicLink(file.toPath()) || file.length() != entry.size) return false
        return file.inputStream().use { input ->
            val digest = MessageDigest.getInstance("SHA-256")
            val buffer = ByteArray(64 * 1024)
            while (true) { val n = input.read(buffer); if (n < 0) break; digest.update(buffer, 0, n) }
            digest.digest().hex() == entry.sha
        }
    }

    private fun download(context: Context, staging: File, target: File, entry: Entry, checkCancelled: () -> Unit, progress: (Long) -> Unit) {
        val compressed = File.createTempFile("download-", ".gz.partial", staging)
        val unpacked = File.createTempFile("object-", ".partial", staging)
        var connection: HttpURLConnection? = null
        try {
            // Shipped packs use the same compressed bytes, checksums and atomic
            // installer as downloads, so the new native scripts work offline.
            val bundled = try { context.assets.open("bundled/" + entry.url.removeSuffix(".gz") + ".pack") }
                catch (_: java.io.FileNotFoundException) { null }
            val source = bundled ?: run {
                connection = URI(ORIGIN + entry.url).toURL().openConnection() as HttpURLConnection
                requireNotNull(connection).apply {
                    connectTimeout = 15_000; readTimeout = 15_000; instanceFollowRedirects = false
                    setRequestProperty("Accept-Encoding", "identity")
                    check(responseCode == 200) { "Language download returned HTTP $responseCode" }
                }.inputStream
            }
            val digest = MessageDigest.getInstance("SHA-256")
            var count = 0L
            var lastProgress = 0L
            source.use { input -> FileOutputStream(compressed).use { output ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    checkCancelled()
                    val n = input.read(buffer); if (n < 0) break
                    count += n; check(count <= entry.gzipSize) { "Language download exceeded expected size" }
                    digest.update(buffer, 0, n); output.write(buffer, 0, n)
                    val now = android.os.SystemClock.uptimeMillis()
                    if (now - lastProgress >= 150) { progress(count); lastProgress = now }
                }
            } }
            check(count == entry.gzipSize && digest.digest().hex() == entry.gzipSha) { "Language download checksum mismatch" }
            val rawDigest = MessageDigest.getInstance("SHA-256")
            var rawSize = 0L
            GZIPInputStream(compressed.inputStream()).use { input -> FileOutputStream(unpacked).use { output ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    checkCancelled()
                    val n = input.read(buffer); if (n < 0) break
                    rawSize += n; check(rawSize <= entry.size) { "Language data exceeded expected size" }
                    rawDigest.update(buffer, 0, n); output.write(buffer, 0, n)
                }
                output.fd.sync()
            } }
            check(rawSize == entry.size && rawDigest.digest().hex() == entry.sha) { "Language data checksum mismatch" }
            check(unpacked.setReadOnly()) { "Could not protect language data" }
            // Replacement renames an inode; it never truncates one borrowed by
            // a live Rust mapping. Existing sessions remain valid during repair.
            Files.move(unpacked.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } finally { connection?.disconnect(); compressed.delete(); unpacked.delete() }
    }

    private fun ByteArray.hex() = joinToString("") { "%02x".format(it.toInt() and 255) }
}
