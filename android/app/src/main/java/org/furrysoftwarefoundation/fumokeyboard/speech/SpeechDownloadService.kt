package org.furrysoftwarefoundation.fumokeyboard.speech

import org.furrysoftwarefoundation.fumokeyboard.i18n.formatUiPercent
import org.furrysoftwarefoundation.fumokeyboard.R
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.furrysoftwarefoundation.fumokeyboard.SpeechModelsActivity
import uniffi.ime_speech.ModelId

/** Keeps user-started model transfers alive while the settings screen is closed. */
class SpeechDownloadService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val repository by lazy { SpeechRepository.get(this) }
    private val manager by lazy { getSystemService(NotificationManager::class.java) }
    private var observer: Job? = null
    private var latestStartId = 0
    private var visible = emptySet<ModelId>()
    private val percentages = mutableMapOf<ModelId, Int>()
    private var summaryCount = -1

    override fun onCreate() {
        super.onCreate()
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                getString(R.string.ui_speech_model_downloads),
                NotificationManager.IMPORTANCE_LOW
            )
        )
    }

    override fun onBind(intent: Intent?): IBinder? = null
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        latestStartId = startId
        startForeground(
            SUMMARY,
            summary(repository.state.value),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        )
        val model = ModelId.entries.find { it.name == intent?.getStringExtra(MODEL) }
        if (model != null) repository.download(model)
        if (observer?.isActive != true) observer = scope.launch {
            while (isActive) {
                val state = repository.state.value
                render(state)
                if (state.downloading.isEmpty()) {
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelfResult(latestStartId)
                    break
                }
                delay(1000)
            }
        }
        return START_NOT_STICKY
    }

    private fun builder(title: String): Notification.Builder = Notification.Builder(this, CHANNEL)
        .setSmallIcon(android.R.drawable.stat_sys_download)
        .setContentTitle(title)
        .setContentIntent(
            PendingIntent.getActivity(
                this,
                0,
                Intent(this, SpeechModelsActivity::class.java),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            )
        )
        .setOnlyAlertOnce(true)
        .setGroup(CHANNEL)

    private fun summary(state: SpeechModels): Notification = builder(getString(R.string.ui_speech_model_downloads))
        .setContentText(if (state.downloading.isEmpty()) getString(R.string.ui_preparing_download) else resources.getQuantityString(R.plurals.ui_downloads_in_progress, state.downloading.size, state.downloading.size))
        .setGroupSummary(true).setOngoing(true)
        .setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        .build()

    private fun render(state: SpeechModels) {
        if (summaryCount != state.downloading.size) {
            manager.notify(SUMMARY, summary(state))
            summaryCount = state.downloading.size
        }
        for ((model, progress) in state.downloading) {
            val info = state.models.find { it.id == model }
            val percent = (progress * 100).toInt().coerceIn(0, 100)
            if (percentages.put(model, percent) == percent) continue
            val language = when (info?.languages?.singleOrNull()) {
                uniffi.ime_core.Language.LATIN -> getString(R.string.ui_english)
                uniffi.ime_core.Language.JAPANESE -> getString(R.string.ui_japanese)
                uniffi.ime_core.Language.CHINESE -> getString(R.string.ui_chinese)
                uniffi.ime_core.Language.KOREAN -> getString(R.string.ui_korean)
                null -> ""
            }
            val cancel = PendingIntent.getBroadcast(
                this, model.ordinal,
                Intent(this, CancelSpeechDownloadReceiver::class.java).putExtra(MODEL, model.name),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            )
            manager.notify(
                notificationId(model), builder(info?.name ?: model.name)
                    .setContentText(getString(R.string.ui_1_s_2_s, language, formatUiPercent(percent / 100.0)))
                    .setProgress(100, percent, false).setOngoing(true)
                    .addAction(Notification.Action.Builder(null, getString(R.string.ui_cancel), cancel).build()).build()
            )
        }
        for (model in visible - state.downloading.keys) {
            percentages.remove(model)
            val message = state.downloadMessages[model].orEmpty()
            if (message == "Download cancelled") manager.cancel(notificationId(model))
            else manager.notify(
                notificationId(model),
                builder(state.models.find { it.id == model }?.name ?: model.name)
                    .setSmallIcon(android.R.drawable.stat_sys_download_done)
                    .setContentText(if (message.isBlank()) getString(R.string.ui_download_complete) else getString(R.string.ui_download_failed_1_s, message))
                    .setAutoCancel(true).build()
            )
        }
        visible = state.downloading.keys.toSet()
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        repository.state.value.downloading.keys.forEach(repository::cancelDownload)
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        repository.state.value.downloading.keys.forEach(repository::cancelDownload)
        visible.forEach { manager.cancel(notificationId(it)) }
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "speech_downloads"
        private const val SUMMARY = 7100
        const val MODEL = "model"
        fun notificationId(model: ModelId) = SUMMARY + 1 + model.ordinal
        fun start(context: Context, model: ModelId) {
            context.startForegroundService(
                Intent(
                    context,
                    SpeechDownloadService::class.java
                ).putExtra(MODEL, model.name)
            )
        }
    }
}

class CancelSpeechDownloadReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val model =
            ModelId.entries.find { it.name == intent.getStringExtra(SpeechDownloadService.MODEL) }
                ?: return
        SpeechRepository.get(context).cancelDownload(model)
    }
}
