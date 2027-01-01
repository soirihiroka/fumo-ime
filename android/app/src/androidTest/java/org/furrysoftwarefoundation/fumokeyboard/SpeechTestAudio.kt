package org.furrysoftwarefoundation.fumokeyboard

import android.content.Context
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

internal fun speechTestAudio(context: Context, name: String = "speech-reference.wav"): List<Float> {
    val reference = File(context.cacheDir, name)
    require(reference.exists()) { "Push the 16 kHz reference WAV to app cache: $name" }
    val bytes = reference.readBytes()
    val wave = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
    require(bytes.size >= 12)
    require(String(bytes, 0, 4) == "RIFF" && String(bytes, 8, 4) == "WAVE")
    var position = 12
    var samples: List<Float>? = null
    while (position + 8 <= bytes.size) {
        val chunk = String(bytes, position, 4)
        val size = wave.getInt(position + 4)
        require(size >= 0 && size <= bytes.size - position - 8)
        if (chunk == "fmt ") {
            require(size >= 16)
            require(wave.getShort(position + 8).toInt() == 1)
            require(wave.getShort(position + 10).toInt() == 1)
            require(wave.getInt(position + 12) == 16000)
            require(wave.getShort(position + 22).toInt() == 16)
        }
        if (chunk == "data") samples = List(size / 2) { wave.getShort(position + 8 + it * 2) / 32768f }
        position += 8 + size + size % 2
    }
    return requireNotNull(samples)
}
