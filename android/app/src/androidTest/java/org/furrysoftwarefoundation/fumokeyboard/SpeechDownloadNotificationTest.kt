package org.furrysoftwarefoundation.fumokeyboard

import android.Manifest
import android.app.NotificationManager
import android.content.Context
import androidx.test.core.app.ActivityScenario
import androidx.lifecycle.Lifecycle
import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.speech.SpeechDownloadService
import org.furrysoftwarefoundation.fumokeyboard.speech.SpeechRepository
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_speech.ModelId

class SpeechDownloadNotificationTest {
    @Test fun downloadsContinueInBackgroundAndCancelIndependently() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val notificationsEnabled = InstrumentationRegistry.getArguments().getString("speechNotificationPermission") != "denied"
        if (notificationsEnabled) instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        else assertEquals(android.content.pm.PackageManager.PERMISSION_DENIED, context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS))
        val prefs = context.getSharedPreferences("speech", Context.MODE_PRIVATE)
        val key = "moonshine_streaming_mit_v1"
        val wasAccepted = prefs.getBoolean(key, false)
        val existed = prefs.contains(key)
        val repository = SpeechRepository.get(context)
        val manager = context.getSystemService(NotificationManager::class.java)
        val first = ModelId.ENGLISH_MEDIUM
        val second = ModelId.ENGLISH_SMALL
        fun await(description: String, check: () -> Boolean) {
            val until = System.currentTimeMillis() + 30_000
            while (!check() && System.currentTimeMillis() < until) Thread.sleep(100)
            assertTrue(description, check())
        }
        try {
            ActivityScenario.launch(SpeechModelsActivity::class.java).use { scenario ->
                await("Catalog ready") { repository.state.value.models.isNotEmpty() }
                org.junit.Assume.assumeFalse("Test requires two uninstalled models", repository.state.value.models.any { it.id in setOf(first, second) && it.installed })
                repository.acceptModelLicense()
                scenario.onActivity { activity ->
                    SpeechDownloadService.start(activity, first)
                    SpeechDownloadService.start(activity, second)
                }
                await("Both transfers started") { repository.state.value.downloading.keys.containsAll(listOf(first, second)) }
                if (notificationsEnabled) await("Both notifications posted") {
                    manager.activeNotifications.map { it.id }.containsAll(listOf(SpeechDownloadService.notificationId(first), SpeechDownloadService.notificationId(second)))
                }
                scenario.moveToState(Lifecycle.State.CREATED)
                val before = repository.state.value.downloading[second] ?: 0f
                if (notificationsEnabled) {
                    val firstNotification = manager.activeNotifications.single { it.id == SpeechDownloadService.notificationId(first) }
                    firstNotification.notification.actions.single().actionIntent.send()
                } else repository.cancelDownload(first)
                await("First transfer cancelled") { first !in repository.state.value.downloading }
                assertEquals("Download cancelled", repository.state.value.downloadMessages[first])
                await("Second transfer continues after first cancellation") {
                    (repository.state.value.downloading[second] ?: 0f) > before || repository.state.value.models.any { it.id == second && it.installed }
                }
                assertNotEquals("Download cancelled", repository.state.value.downloadMessages[second])
                repository.cancelDownload(second)
                await("Downloads stopped") { repository.state.value.downloading.isEmpty() }
                await("Progress notifications removed") {
                    manager.activeNotifications.none { it.id == SpeechDownloadService.notificationId(first) || (it.id == SpeechDownloadService.notificationId(second) && it.isOngoing) }
                }
            }
        } finally {
            repository.cancelDownload(first)
            repository.cancelDownload(second)
            prefs.edit().apply { if (existed) putBoolean(key, wasAccepted) else remove(key) }.commit()
        }
    }
}
