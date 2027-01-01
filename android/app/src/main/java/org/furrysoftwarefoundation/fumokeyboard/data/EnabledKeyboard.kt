package org.furrysoftwarefoundation.fumokeyboard.data

import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import java.util.Locale

/** A saved profile identifies its language and native layout independently. */
data class EnabledKeyboard(val locale: String, val layout: String) {
    val id: String get() = "$locale:$layout"
    val language: InputLanguage
        get() = when (locale.substringBefore('_').substringBefore('-')) {
            "ja" -> InputLanguage.JAPANESE
            "zh" -> InputLanguage.CHINESE
            "ko" -> InputLanguage.KOREAN
            else -> InputLanguage.LATIN
        }
    val name: String
        get() = when (locale) {
            "en_US" -> "English (US)"
            "es_ES" -> "Español (España)"
            "es_MX" -> "Español (México)"
            "fr_FR" -> "Français"
            "de_DE" -> "Deutsch"
            "it_IT" -> "Italiano"
            "pt_BR" -> "Português (Brasil)"
            "ru_RU" -> "Русский"
            "he_IL" -> "עברית"
            "ar_SA" -> "العربية"
            "hi_IN" -> "हिन्दी"
            "ja_JP" -> "日本語"
            "ko_KR" -> "한국어"
            "zh_TW" -> "中文（繁體・臺灣）"
            "zh_HK" -> "中文（繁體・香港）"
            "zh_CN" -> "中文（简体）"
            else -> Locale.forLanguageTag(locale.replace('_', '-')).let { it.getDisplayName(it) }
        }
    val layoutName: String
        get() = when (layout) {
            "dubeolsik" -> "두벌식 · Dubeolsik"
            "gojuon" -> "五十音"
            "kana12" -> "12キー（フリック・トグル）"
            "godan" -> "Godan（五段）"
            "kana_jis" -> "JISかな"
            "pinyin9" -> if(locale=="zh_CN") "拼音 · 九键" else "拼音 · 九鍵"
            "zhuyin" -> "注音 · 標準"
            "zhuyin9" -> "注音 · 九鍵"
            "shuangpin" -> "双拼 · 小鹤"
            "cangjie" -> "倉頡"
            "quick" -> "速成"
            "stroke" -> if(locale=="zh_CN") "笔画" else "筆畫"
            "wubi" -> "五笔"
            "q9" -> "九方 Q9"
            "cyrillic" -> if (locale.startsWith("sr")) "ЉЊЕРТЗ" else "ЙЦУКЕН"
            "qwerty" -> when (language) {
                InputLanguage.JAPANESE -> "ローマ字 · QWERTY"
                InputLanguage.CHINESE -> "拼音 · QWERTY"
                else -> when {locale.startsWith("el") -> "Ελληνικό";locale.startsWith("he") -> "עברית";locale.startsWith("ar") -> "العربية";locale.startsWith("hi") -> "देवनागरी · InScript";else -> "QWERTY"}
            }
            else -> layout.uppercase(Locale.ROOT)
        }
    val setupDescription: String?
        get() = when(layout) {
            "q9" -> "Requires an imported Q9 code table"
            "zhuyin" -> "Traditional Chinese · 繁體中文 · Standard 37-symbol Zhuyin with tone keys"
            "zhuyin9" -> "Traditional Chinese · 繁體中文 · Nine-key Zhuyin"
            else -> null
        }
    val label: String get() = "$name · $layoutName"

    companion object {
        // Existing saved IDs/defaults stay stable across catalog expansion.
        val defaults = listOf(EnabledKeyboard("en_US", "qwerty"), EnabledKeyboard("ja_JP", "qwerty"))
        val available = defaults + listOf(
            EnabledKeyboard("en_US", "dvorak"),
            EnabledKeyboard("en_GB", "qwerty"),
            EnabledKeyboard("en_AU", "qwerty"),
            EnabledKeyboard("en_CA", "qwerty"),
            EnabledKeyboard("en_IN", "qwerty"),
            EnabledKeyboard("en_KE", "qwerty"),
            EnabledKeyboard("en_NG", "qwerty"),
            EnabledKeyboard("en_PH", "qwerty"),
            EnabledKeyboard("en_ZA", "qwerty"),
            EnabledKeyboard("es_ES", "qwerty"),
            EnabledKeyboard("es_MX", "qwerty"),
            EnabledKeyboard("es_AR", "qwerty"),
            EnabledKeyboard("es_US", "qwerty"),
            EnabledKeyboard("fr_FR", "azerty"),
            EnabledKeyboard("fr_FR", "qwerty"),
            EnabledKeyboard("fr_BE", "azerty"),
            EnabledKeyboard("fr_CA", "qwerty"),
            EnabledKeyboard("fr_CH", "qwertz"),
            EnabledKeyboard("de_DE", "qwertz"),
            EnabledKeyboard("de_DE", "qwerty"),
            EnabledKeyboard("de_CH", "qwertz"),
            EnabledKeyboard("it_IT", "qwerty"),
            EnabledKeyboard("it_CH", "qwertz"),
            EnabledKeyboard("pt_BR", "qwerty"),
            EnabledKeyboard("ru_RU", "cyrillic"),
            EnabledKeyboard("he_IL", "qwerty"),
            EnabledKeyboard("ar_SA", "qwerty"),
            EnabledKeyboard("ar_EG", "qwerty"),
            EnabledKeyboard("ar_MA", "qwerty"),
            EnabledKeyboard("hi_IN", "qwerty"),
            EnabledKeyboard("cs_CZ", "qwertz"),
            EnabledKeyboard("da_DK", "qwerty"),
            EnabledKeyboard("el_GR", "qwerty"),
            EnabledKeyboard("fi_FI", "qwerty"),
            EnabledKeyboard("hr_HR", "qwertz"),
            EnabledKeyboard("lt_LT", "qwerty"),
            EnabledKeyboard("lv_LV", "qwerty"),
            EnabledKeyboard("nb_NO", "qwerty"),
            EnabledKeyboard("nl_NL", "qwerty"),
            EnabledKeyboard("nl_BE", "azerty"),
            EnabledKeyboard("pl_PL", "qwerty"),
            EnabledKeyboard("pt_PT", "qwerty"),
            EnabledKeyboard("ro_RO", "qwerty"),
            EnabledKeyboard("ro_MD", "qwerty"),
            EnabledKeyboard("sl_SI", "qwertz"),
            EnabledKeyboard("sr_RS", "cyrillic"),
            EnabledKeyboard("sv_SE", "qwerty"),
            EnabledKeyboard("tr_TR", "qwerty"),

            EnabledKeyboard("zh_CN", "qwerty"),
            EnabledKeyboard("zh_CN", "pinyin9"),
            EnabledKeyboard("zh_CN", "shuangpin"),
            EnabledKeyboard("zh_CN", "stroke"),
            EnabledKeyboard("zh_CN", "wubi"),
            EnabledKeyboard("zh_TW", "zhuyin"),
            EnabledKeyboard("zh_TW", "zhuyin9"),
            EnabledKeyboard("zh_TW", "qwerty"),
            EnabledKeyboard("zh_TW", "pinyin9"),
            EnabledKeyboard("zh_TW", "cangjie"),
            EnabledKeyboard("zh_TW", "quick"),
            EnabledKeyboard("zh_TW", "q9"),
            EnabledKeyboard("zh_HK", "cangjie"),
            EnabledKeyboard("zh_HK", "quick"),
            EnabledKeyboard("zh_HK", "zhuyin"),
            EnabledKeyboard("zh_HK", "zhuyin9"),
            EnabledKeyboard("zh_HK", "qwerty"),
            EnabledKeyboard("zh_HK", "pinyin9"),
            EnabledKeyboard("zh_HK", "q9"),
            EnabledKeyboard("ko_KR", "dubeolsik"),
            EnabledKeyboard("ja_JP", "gojuon"),
            EnabledKeyboard("ja_JP", "kana12"),
            EnabledKeyboard("ja_JP", "godan"),
            EnabledKeyboard("ja_JP", "kana_jis"),
        )

        /** Native names remain visible while English/script/method searches work. */
        fun languagesMatching(query: String, displayLocale: Locale = Locale.getDefault()): List<EnabledKeyboard> {
            val terms = query.trim().lowercase(Locale.ROOT).split(Regex("\\s+")).filter { it.isNotEmpty() }
            return available.distinctBy { it.locale }.filter { language ->
                val aliases = when(language.locale) {
                    "he_IL" -> "Hebrew Ivrit RTL right to left עברית"
                    "ar_SA", "ar_EG", "ar_MA" -> "Arabic RTL right to left العربية"
                    "en_GB" -> "UK Britain British"
                    "hi_IN" -> "Hindi Devanagari InScript हिन्दी हिंदी देवनागरी"
                    "zh_CN" -> "Chinese Simplified Hans Mandarin 简体 簡體 拼音 Pinyin"
                    "zh_TW" -> "Chinese Traditional Hant Mandarin Taiwan 台灣 臺灣 繁體 繁体 Zhuyin Bopomofo 注音"
                    "zh_HK" -> "Chinese Traditional Hant Hong Kong 香港 繁體 繁体 Cangjie Quick 倉頡 速成 Zhuyin Bopomofo 注音"
                    else -> ""
                }
                val english = Locale.forLanguageTag(language.locale.replace('_','-')).getDisplayName(Locale.ENGLISH)
                val localized = Locale.forLanguageTag(language.locale.replace('_','-')).getDisplayName(displayLocale)
                val text = (language.name + " " + language.locale + " " + language.locale.replace('_', '-') + " " + english + " " + localized + " " + aliases + " " +
                    available.filter { it.locale == language.locale }.joinToString(" ") { it.layoutName + " " + it.layout })
                    .lowercase(Locale.ROOT)
                terms.all { it in text }
            }
        }

        fun decode(value: String?): List<EnabledKeyboard> =
            value?.split(';')?.mapNotNull { id -> available.find { it.id == id } }
                ?.distinct()?.takeIf { it.isNotEmpty() } ?: defaults
    }
}
