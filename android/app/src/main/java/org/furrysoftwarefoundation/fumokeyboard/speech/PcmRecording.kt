package org.furrysoftwarefoundation.fumokeyboard.speech

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import java.util.concurrent.atomic.AtomicBoolean

/** Captures the 16 kHz mono PCM expected by the portable speech engine. */
@SuppressLint("MissingPermission") // The IME checks RECORD_AUDIO; start also catches SecurityException.
class PcmRecording : AutoCloseable {
    private val stopped = AtomicBoolean(false)
    private val released = AtomicBoolean(false)
    private val audio = AudioRecord.Builder()
        .setAudioSource(MediaRecorder.AudioSource.VOICE_RECOGNITION)
        .setAudioFormat(
            AudioFormat.Builder().setSampleRate(16_000)
                .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build()
        )
        .setBufferSizeInBytes(
            maxOf(
                32_000, AudioRecord.getMinBufferSize(
                    16_000,
                    AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT
                )
            )
        ).build()

    init {
        try {
            check(audio.state == AudioRecord.STATE_INITIALIZED); audio.startRecording()
        } catch (error: Exception) {
            audio.release(); throw error
        }
    }

    fun read(onSamples: (List<Float>) -> Unit) {
        var received = 0
        val buffer = ShortArray(1600)
        try {
            while (!stopped.get() && received < 16_000 * 120) {
                val count = audio.read(buffer, 0, buffer.size, AudioRecord.READ_BLOCKING)
                if (count < 0) {
                    check(stopped.get()) { "Microphone read failed ($count)" }
                    break
                }
                if (count > 0) onSamples(List(count) { buffer[it] / 32768f })
                received += count
            }
        } finally {
            close()
        }
    }

    fun stop() {
        if (!stopped.getAndSet(true)) runCatching { audio.stop() }
    }

    override fun close() {
        stop()
        if (!released.getAndSet(true)) audio.release()
    }
}
