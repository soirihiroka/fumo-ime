package org.furrysoftwarefoundation.fumokeyboard

import android.content.Context
import android.content.ContextWrapper
import android.system.Os
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.CancellationException
import org.furrysoftwarefoundation.fumokeyboard.bridge.LanguageData
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test

/** Real static HTTPS downloads into an isolated owned directory, never the
 * user's language store. Run explicitly with languagePacksTest=true. */
class LanguageDataInstrumentedTest {
    @Test fun shippedPacksInstallWithExactBytesInAnEmptyStore() {
        val target=InstrumentationRegistry.getInstrumentation().targetContext
        val work=File(target.cacheDir,"native-language-test-${UUID.randomUUID()}").apply { check(mkdirs()) }
        val context=IsolatedContext(target,work)
        try {
            val catalog=context.assets.open("catalog.json").bufferedReader().use {JSONObject(it.readText())}.getJSONArray("packs")
            for((id,locale) in listOf("en" to "en_US","he" to "he_IL","ar" to "ar_SA","hi" to "hi_IN")) {
                val pack=(0 until catalog.length()).map(catalog::getJSONObject).single {it.getString("id")==id}
                val entries=pack.getJSONArray("files")
                // Every object must be physically shipped, so this fresh-store
                // test cannot pass through a network fallback for these packs.
                for(i in 0 until entries.length()) {
                    val entry=entries.getJSONObject(i)
                    context.assets.open("bundled/"+entry.getString("url").removeSuffix(".gz")+".pack").use {
                        assertEquals(0x1f,it.read()); assertEquals(0x8b,it.read())
                    }
                }
                assertTrue(LanguageData.ensure(context,locale).changed)
                for(i in 0 until entries.length()) {
                    val entry=entries.getJSONObject(i)
                    val file=File(work,"language-data/v1/objects/"+entry.getString("sha256"))
                    assertEquals(entry.getLong("bytes"),file.length())
                    assertEquals(entry.getString("sha256"),digest(file))
                }
                assertFalse(LanguageData.ensure(context,locale).changed)
            }
        } finally { assertTrue(work.deleteRecursively()) }
    }

    @Test fun prepareSelectedNativeKeyboardFixtures() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("installKeyboardLanguageFixtures") == "true")
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val locales = InstrumentationRegistry.getArguments().getString("languagePackLocales",
            "en_US,ja_JP,zh_TW,ko_KR,ru_RU,es_ES").split(',')
        for (locale in locales) {
            LanguageData.ensure(context, locale)
            assertTrue("Selected live-test language is installed: $locale", LanguageData.installed(context, locale))
        }
    }
    private class IsolatedContext(context: Context, val work: File) : ContextWrapper(context) {
        override fun getApplicationContext(): Context = this
        override fun createDeviceProtectedStorageContext(): Context = this
        override fun getNoBackupFilesDir(): File = work
    }
    private fun fixture(run: (IsolatedContext, File, JSONObject) -> Unit) {
        assumeTrue(InstrumentationRegistry.getArguments().getString("languagePacksTest") == "true")
        val target = InstrumentationRegistry.getInstrumentation().targetContext
        val work = File(target.cacheDir, "language-test-${UUID.randomUUID()}")
        assertTrue(work.mkdirs())
        val context = IsolatedContext(target, work)
        val catalog = context.assets.open("catalog.json").bufferedReader().use { JSONObject(it.readText()) }
        val packs = catalog.getJSONArray("packs")
        val pack = (0 until packs.length()).map(packs::getJSONObject).single { it.getString("id") == "es" }
        val environment = LanguageData.prepare(target).absolutePath
        try { run(context, File(work, "language-data/v1"), pack) }
        finally {
            assertTrue("Delete only this test's owned directory", work.deleteRecursively())
            assertEquals("Installing files must not reconfigure a live decoder", environment, Os.getenv("FUMO_LANGUAGE_DATA"))
        }
    }
    private fun digest(file: File): String = file.inputStream().use { input ->
        val hash = MessageDigest.getInstance("SHA-256")
        val bytes = ByteArray(64 * 1024)
        while (true) { val n = input.read(bytes); if (n < 0) break; hash.update(bytes, 0, n) }
        hash.digest().joinToString("") { "%02x".format(it.toInt() and 255) }
    }
    private fun verify(root: File, pack: JSONObject) {
        val files = pack.getJSONArray("files")
        val expected = (0 until files.length()).map { files.getJSONObject(it).getString("sha256") }.toSet()
        assertEquals("Download selected Spanish only, no implicit English or other language", expected,
            File(root, "objects").listFiles().orEmpty().map { it.name }.toSet())
        for (i in 0 until files.length()) {
            val entry = files.getJSONObject(i)
            val file = File(root, "objects/${entry.getString("sha256")}")
            assertEquals(entry.getLong("bytes"), file.length())
            assertEquals(entry.getString("sha256"), digest(file))
        }
        assertEquals(pack.getString("revision") + "\n", File(root, "packs/es.ready").readText())
        assertFalse("No incomplete downloads remain", File(root, "staging/es").exists())
    }
    @Test fun selectedLanguageHasExactBytesAndAnOfflineFastPath() = fixture { context, root, pack ->
        val first = LanguageData.ensure(context, "es_ES")
        assertTrue(first.changed)
        verify(root, pack)
        val before = File(root, "objects").listFiles().orEmpty().associate { it.name to it.lastModified() }
        val second = LanguageData.ensure(context, "es_MX")
        assertFalse("Region aliases reuse the installed pack without network", second.changed)
        assertEquals(first.token, second.token)
        assertEquals(before, File(root, "objects").listFiles().orEmpty().associate { it.name to it.lastModified() })
    }
    @Test fun aCorruptedObjectIsRepairedBeforeThePackBecomesReady() = fixture { context, root, pack ->
        val first = LanguageData.ensure(context, "es_ES")
        val entry = pack.getJSONArray("files").getJSONObject(0)
        val file = File(root, "objects/${entry.getString("sha256")}")
        val mtime = file.lastModified()
        assertTrue(file.setWritable(true))
        java.io.RandomAccessFile(file, "rw").use { it.seek(0); it.writeByte(0) }
        assertTrue(file.setLastModified(mtime + 2000))
        assertNotEquals(entry.getString("sha256"), digest(file))
        var receiptAbsentDuringRepair = false
        val repaired = LanguageData.ensure(context, "es_ES") {
            if (!File(root, "packs/es.ready").exists()) receiptAbsentDuringRepair = true
        }
        assertTrue(repaired.changed)
        assertNotEquals(first.token, repaired.token)
        assertTrue(receiptAbsentDuringRepair)
        verify(root, pack)
    }
    @Test fun cancellationDoesNotPublishAndTheNextAttemptRetiresAbandonedFiles() = fixture { context, root, pack ->
        var checks = 0
        try {
            LanguageData.ensure(context, "es_ES") { if (++checks >= 4) throw CancellationException("Test cancellation") }
            fail("Cancellation must abort installation")
        } catch (_: CancellationException) { }
        assertFalse(File(root, "packs/es.ready").exists())
        assertFalse(File(root, "staging/es").exists())
        val abandoned = File(root, "staging/es/abandoned.partial")
        assertTrue(abandoned.parentFile!!.mkdirs()); abandoned.writeText("interrupted download")
        val other = File(root, "staging/fr/keep.txt")
        assertTrue(other.parentFile!!.mkdirs()); other.writeText("different pack")
        assertTrue(LanguageData.ensure(context, "es_ES").changed)
        verify(root, pack)
        assertTrue("Cleanup must preserve another pack's files", other.isFile)
    }
}
