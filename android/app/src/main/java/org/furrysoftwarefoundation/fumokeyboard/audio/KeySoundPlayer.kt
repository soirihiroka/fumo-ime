package org.furrysoftwarefoundation.fumokeyboard.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.SoundPool

/** Predecoded, bounded polyphony: typing never opens files or waits for a decoder. Main-thread owned. */
class KeySoundPlayer(context: Context) : AutoCloseable {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val loaded = mutableSetOf<Int>()
    private val samples = mutableMapOf<KeySound, Int>()
    private var pendingPreview: Pair<KeySound, Float>? = null
    private var closed = false

    private val application = context.applicationContext
    private val poolHandle = lazy {
        val created = SoundPool.Builder().setMaxStreams(4).setAudioAttributes(
            AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build(),
        ).build()
        created.setOnLoadCompleteListener { _, id, status ->
            if (!closed) {
                if (status == 0) loaded.add(id)
                pendingPreview?.takeIf { samples[it.first] == id }?.let { (sound, volume) ->
                    pendingPreview = null
                    if (status == 0) play(sound, volume)
                }
            }
        }
        KeySound.entries.forEach { sound ->
            sound.resource?.let { samples[sound] = created.load(application, it, 1) }
        }
        created
    }

    /** System clicks use Android's existing sound bank, with no custom pool. */
    fun prepare(sound: KeySound) {
        if (!closed && sound != KeySound.SYSTEM) poolHandle.value
    }

    fun play(sound: KeySound, volume: Float, preview: Boolean = false) {
        if (closed) return
        if (preview) pendingPreview = null
        val gain = volume.takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: .5f
        if (gain == 0f || audio.ringerMode != AudioManager.RINGER_MODE_NORMAL) return
        if (sound == KeySound.SYSTEM) {
            audio.playSoundEffect(AudioManager.FX_KEY_CLICK, gain)
        } else {
            val pool = poolHandle.value
            val id = samples[sound] ?: return
            if (id in loaded) pool.play(id, gain, gain, 1, 0, 1f)
            else if (preview) pendingPreview = sound to gain
        }
    }

    override fun close() {
        if (closed) return
        closed = true
        pendingPreview = null
        if (poolHandle.isInitialized()) poolHandle.value.release()
        loaded.clear()
    }
}
