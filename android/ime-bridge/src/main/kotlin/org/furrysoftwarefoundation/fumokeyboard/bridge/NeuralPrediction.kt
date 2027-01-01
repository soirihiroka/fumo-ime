package org.furrysoftwarefoundation.fumokeyboard.bridge

import android.content.Context
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import uniffi.ime_bindings.ContextPredictor
import uniffi.ime_bindings.EngineException
import uniffi.ime_bindings.PredictionControl

/** The IME owns the worker and cancellation. Rust owns the optional local predictor. */
class NeuralPrediction private constructor(private val predictor: ContextPredictor) : AutoCloseable {
    fun suggest(
        context: String,
        language: InputLanguage,
        limit: Int = 3,
        shouldContinue: () -> Boolean = { true },
    ): List<String> {
        val control = object : PredictionControl {
            override fun isCurrent() = shouldContinue()
        }
        return try {
            predictor.suggest(context.takeLast(192), language.toEngine(), limit.coerceAtLeast(0).toUInt(), control)
        } catch (error: EngineException.Engine) {
            throw IllegalStateException(error.reason, error)
        }
    }

    override fun close() = predictor.close()

    companion object {
        fun openIfInstalled(context: Context): NeuralPrediction? {
            val folder = context.noBackupFilesDir.resolve("prediction")
            val weights = folder.resolve("rwkv.bin")
            val vocabulary = folder.resolve("tokenizer.bin")
            if (!weights.isFile || !vocabulary.isFile) return null
            return NeuralPrediction(ContextPredictor(weights.absolutePath, vocabulary.absolutePath))
        }
    }
}
