package org.furrysoftwarefoundation.fumokeyboard

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.data.ClipboardHistory
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

@RunWith(AndroidJUnit4::class)
class ClipboardHistoryInstrumentedTest {
    @Test fun pinningAndDisabledCaptureNeverEraseHistory() {
        val file=File.createTempFile("clipboard-retention", ".json", InstrumentationRegistry.getInstrumentation().targetContext.cacheDir)
        var time=1_000L
        try {
            val store=ClipboardHistory(file) { time }
            store.add("Pinned")
            val pinnedId=store.entries().single().id
            store.pin(setOf(pinnedId),true)
            store.add("Recent")
            store.setEnabled(false)
            store.capture("Ignored", "disabled-copy")
            assertFalse(store.read().contains("Ignored"))
            time+=3_600_001L
            assertEquals(listOf("Pinned","Recent"),store.read())
            assertTrue(file.readText().contains("Recent"))
            store.edit(pinnedId,"Edited")
            assertEquals("Edited",store.entries().first().text)
            assertTrue(store.entries().first().pinned)
            store.pin(setOf(pinnedId),false)
            time+=3_600_001L
            assertEquals(setOf("Edited","Recent"),store.read().toSet())
            store.setEnabled(true)
            assertEquals(setOf("New","Edited","Recent"),store.capture("New","new-copy").toSet())
        } finally {
            file.delete()
            File(file.parentFile,file.name+".last").delete()
            File(file.parentFile,file.name+".enabled").delete()
        }
    }

    @Test fun historyPreservesFullTextDeduplicatesAndDeletes() {
        val file=File.createTempFile("clipboard-test", ".json", InstrumentationRegistry.getInstrumentation().targetContext.cacheDir)
        try {
            val store=ClipboardHistory(file)
            assertTrue(store.read().isEmpty())
            repeat(35) { store.add("Entry $it") }
            assertEquals(35,store.read().size)
            store.add("Entry 20")
            assertEquals("Entry 20",ClipboardHistory(file).read().first())
            assertEquals(1,store.read().count { it=="Entry 20" })
            store.add("あ".repeat(12000))
            assertEquals(12000,store.read().first().length)
            store.save(store.read().filterNot { it=="Entry 20" })
            assertFalse(store.read().contains("Entry 20"))
            store.capture("Copied text", "copy-1")
            store.save(emptyList())
            assertTrue(ClipboardHistory(file).capture("Copied text", "copy-1").isEmpty())
            assertEquals(listOf("Copied text"), ClipboardHistory(file).capture("Copied text", "copy-2"))
            store.save(emptyList())
            assertTrue(ClipboardHistory(file).read().isEmpty())
        } finally { file.delete(); File(file.parentFile,file.name+".last").delete() }
    }
}
