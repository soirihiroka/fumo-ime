package org.furrysoftwarefoundation.fumokeyboard.data

import android.content.Context
import org.furrysoftwarefoundation.fumokeyboard.core.ClipboardEntry
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

/** Persistent local clipboard. Only explicit user actions remove saved clips. */
class ClipboardHistory internal constructor(
    private val file: File,
    private val now: () -> Long = System::currentTimeMillis
) {
    constructor(context: Context) : this(File(context.noBackupFilesDir, "clipboard.json"))

    private val lastCapture = File(file.parentFile, file.name + ".last")
    private val enabledFile = File(file.parentFile, file.name + ".enabled")
    val enabled: Boolean
        get() = runCatching {
            enabledFile.readText().toBooleanStrict()
        }.getOrDefault(file.exists())

    fun setEnabled(value: Boolean) {
        enabledFile.writeText(value.toString())
    }

    fun entries(): List<ClipboardEntry> = runCatching {
        val array = JSONArray(file.readText())
        val stored = (0 until array.length()).map { index ->
            val value = array.get(index)
            if (value is JSONObject) ClipboardEntry(
                value.getString("id"),
                value.getString("text"),
                value.getLong("createdAt"),
                value.optBoolean("pinned")
            )
            else ClipboardEntry("legacy-$index", value.toString(), file.lastModified())
        }
        stored.sortedByDescending { it.pinned }
    }.getOrDefault(emptyList())

    private fun store(entries: List<ClipboardEntry>) {
        val array = JSONArray()
        entries.forEach {
            array.put(
                JSONObject().put("id", it.id).put("text", it.text).put("createdAt", it.createdAt)
                    .put("pinned", it.pinned)
            )
        }
        val temporary = File(file.parentFile, file.name + ".tmp")
        temporary.writeText(array.toString())
        check(temporary.renameTo(file)) { "Could not save clipboard history" }
    }

    fun capture(text: String, identity: String): List<String> {
        if (!enabled || runCatching { lastCapture.readText() }.getOrNull() == identity) return read()
        val values = add(text)
        lastCapture.writeText(identity)
        return values
    }

    fun read(): List<String> = entries().map { it.text }
    fun save(values: List<String>) {
        val old = entries()
        store(values.map { text ->
            old.find { it.text == text } ?: ClipboardEntry(
                UUID.randomUUID().toString(), text, now()
            )
        })
    }

    fun add(text: String): List<String> {
        val value = text
        val old = entries()
        val existing = old.find { it.text == value }
        val item = ClipboardEntry(
            existing?.id ?: UUID.randomUUID().toString(),
            value,
            now(),
            existing?.pinned ?: false
        )
        val all = listOf(item) + old.filterNot { it.text == value }
        store(all.sortedByDescending { it.pinned })
        return read()
    }

    fun pin(ids: Set<String>, pinned: Boolean) {
        store(entries().map {
            if (it.id in ids) it.copy(
                pinned = pinned,
                createdAt = now()
            ) else it
        })
    }

    fun remove(ids: Set<String>) {
        store(entries().filterNot { it.id in ids })
    }

    fun edit(id: String?, text: String) {
        if (text.isBlank()) return
        if (id == null) {
            add(text); return
        }
        store(entries().map { if (it.id == id) it.copy(text = text, createdAt = now()) else it })
    }
}
