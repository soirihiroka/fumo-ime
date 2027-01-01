package org.furrysoftwarefoundation.fumokeyboard

import android.content.Context
import android.content.res.Configuration
import android.os.LocaleList
import androidx.test.platform.app.InstrumentationRegistry
import java.util.Locale
import org.furrysoftwarefoundation.fumokeyboard.bridge.R as BridgeR
import org.furrysoftwarefoundation.fumokeyboard.i18n.formatUiPercent
import org.junit.Assert.*
import org.junit.Test

/** Isolated contexts exercise Android resource selection without changing device/app preferences. */
class LocalizationInstrumentedTest {
    private val base get() = InstrumentationRegistry.getInstrumentation().targetContext
    private fun context(tag: String): Context = base.createConfigurationContext(
        Configuration(base.resources.configuration).apply {
            setLocales(LocaleList.forLanguageTags(tag))
        }
    )

    @Test fun everySupportedLocaleResolvesSettingsAndNativeControls() {
        val locales = listOf("cs", "da", "de", "el", "es-ES", "es-MX", "fi", "fr", "hr",
            "it", "ja", "ko", "lt", "lv", "nb", "nl", "pl", "pt-PT", "pt-BR", "ro", "ru",
            "sl", "sr", "sv", "tr", "zh-CN", "zh-TW", "zh-HK")
        for (tag in locales) {
            val localized = context(tag)
            assertNotEquals(tag, context("en").getString(R.string.ui_cancel), localized.getString(R.string.ui_cancel))
            assertNotEquals(tag, context("en").getString(BridgeR.string.native_space), localized.getString(BridgeR.string.native_space))
            // All positional arguments must survive translation with their types and positions.
            for (field in R.string::class.java.fields.filter { it.name.startsWith("ui_") }) {
                val id = field.getInt(null)
                val template = localized.getString(id)
                val formats = Regex("%(\\d+)\\$([sdf])").findAll(template).toList()
                val arguments = Array<Any>(formats.maxOfOrNull { it.groupValues[1].toInt() } ?: 0) { "value" }
                for (format in formats) arguments[format.groupValues[1].toInt() - 1] = when (format.groupValues[2]) {
                    "d" -> 3
                    "f" -> 3.0
                    else -> "value"
                }
                localized.getString(id, *arguments)
            }
        }
    }

    @Test fun unsupportedUiLocaleFallsBackToEnglish() {
        val unsupported = context("vi-VN")
        assertEquals("Cancel", unsupported.getString(R.string.ui_cancel))
        assertEquals("Space", unsupported.getString(BridgeR.string.native_space))
    }

    @Test fun chineseScriptAndRegionalSpanishResolveThroughAndroid() {
        assertEquals(context("es-ES").getString(R.string.ui_cancel), context("es-MX").getString(R.string.ui_cancel))
        assertNotEquals(context("zh-CN").getString(R.string.ui_keyboard_layout), context("zh-TW").getString(R.string.ui_keyboard_layout))
        assertEquals(context("zh-TW").getString(R.string.ui_cancel), context("zh-HK").getString(R.string.ui_cancel))
    }

    @Test fun russianCountsUseDistinctPluralForms() {
        val resources = context("ru").resources
        val forms = listOf(1, 3, 5).map { count ->
            resources.getQuantityString(BridgeR.plurals.native_sticker_count, count, count).replace(Regex("\\d+"), "#")
        }
        assertEquals(3, forms.toSet().size)
    }

    @Test fun percentagesFollowAppLocaleRatherThanProcessDefault() {
        val previous = Locale.getDefault()
        try {
            Locale.setDefault(Locale.US)
            assertEquals(java.text.NumberFormat.getPercentInstance(Locale.GERMAN).format(.5), context("de").formatUiPercent(.5))
        } finally {
            Locale.setDefault(previous)
        }
    }
}
