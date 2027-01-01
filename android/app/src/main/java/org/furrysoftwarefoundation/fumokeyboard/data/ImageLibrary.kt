package org.furrysoftwarefoundation.fumokeyboard.data

import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.Context
import android.graphics.BitmapFactory
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import org.furrysoftwarefoundation.fumokeyboard.core.ImageEntry
import java.io.File
import java.security.MessageDigest
import java.util.UUID

/** Original bytes stay in app-private storage; no catalogue service or transcoding. */
class ImageLibrary(private val context: Context) {
    private val directory = File(context.filesDir, "stickers").apply { mkdirs() }

    fun entries(): List<ImageEntry> = directory.listFiles().orEmpty()
        .filter { it.isFile && !it.name.endsWith(".part") }
        .sortedByDescending { it.lastModified() }
        .mapNotNull { file ->
            MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension)
                ?.let { ImageEntry(file.name, file.absolutePath, it) }
        }

    fun import(uri: Uri) {
        val temporary = File(directory, "${UUID.randomUUID()}.part")
        try {
            val digest = MessageDigest.getInstance("SHA-256")
            context.contentResolver.openInputStream(uri).use { input ->
                requireNotNull(input) { context.getString(R.string.ui_could_not_open_the_selected_image) }
                temporary.outputStream().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    var size = 0L
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        size += count
                        require(size <= 64L * 1024 * 1024) { context.getString(R.string.ui_choose_an_image_smaller_than_64_mb) }
                        output.write(buffer, 0, count); digest.update(buffer, 0, count)
                    }
                }
            }
            val info = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(temporary.absolutePath, info)
            require(info.outWidth > 0 && info.outHeight > 0) { context.getString(R.string.ui_this_image_format_could_not_be_read) }
            val extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(info.outMimeType)
            requireNotNull(extension) { context.getString(R.string.ui_this_image_format_is_not_supported) }
            val id = digest.digest().joinToString("") { "%02x".format(it) }
            val target = File(directory, "$id.$extension")
            if (target.exists()) return
            check(temporary.renameTo(target)) { context.getString(R.string.ui_could_not_store_the_image) }
        } finally {
            temporary.delete()
        }
    }

    fun remove(id: String) {
        entries().find { it.id == id }
            ?.let { check(File(it.path).delete()) { context.getString(R.string.ui_could_not_remove_the_image) } }
    }

    fun contentUri(entry: ImageEntry): Uri =
        FileProvider.getUriForFile(context, "${context.packageName}.images", File(entry.path))
}
