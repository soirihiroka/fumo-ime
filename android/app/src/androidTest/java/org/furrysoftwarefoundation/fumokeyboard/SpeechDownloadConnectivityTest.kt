package org.furrysoftwarefoundation.fumokeyboard

import android.Manifest
import android.content.pm.PackageManager
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.ime_bindings.speechEngine
import uniffi.ime_speech.DownloadProgress
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.SpeechException
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** Real Rust HTTPS/redirect/DNS probe; stops after the first chunk, retains no model. */
class SpeechDownloadConnectivityTest {
    @Test fun modelsDownloadConcurrentlyAndCancelIndependently() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        assertEquals(PackageManager.PERMISSION_GRANTED, context.checkSelfPermission(Manifest.permission.INTERNET))
        val cache = Files.createTempDirectory(context.cacheDir.toPath(), "speech-network-probe-").toFile()
        try {
            speechEngine(cache.absolutePath).use { engine ->
                val pool = Executors.newFixedThreadPool(ModelId.entries.size)
                val receiving = CountDownLatch(ModelId.entries.size)
                try {
                    val probes = ModelId.entries.map { model -> pool.submit {
                        var received = 0uL
                        try {
                            engine.download(model, object : DownloadProgress {
                                override fun update(downloaded: ULong, total: ULong): Boolean {
                                    received = downloaded
                                    if (downloaded == 0uL) return true
                                    receiving.countDown()
                                    assertTrue("All models must receive bytes concurrently", receiving.await(30, TimeUnit.SECONDS))
                                    return false
                                }
                            })
                            error("Probe should cancel after receiving data")
                        } catch (_: SpeechException.Cancelled) {
                            assertTrue("$model must receive real model bytes", received > 0uL)
                            Log.i("FumoSpeechNetwork", "$model concurrent HTTPS download succeeded: $received bytes")
                        }
                    } }
                    probes.forEach { it.get(60, TimeUnit.SECONDS) }
                    assertTrue("Cancelled downloads must remove partial files", cache.walkTopDown().none { it.extension == "part" })
                } finally { pool.shutdownNow() }
            }
        } finally { cache.deleteRecursively() }
    }
}
