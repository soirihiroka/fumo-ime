package org.furrysoftwarefoundation.fumokeyboard.spell

import android.service.textservice.SpellCheckerService
import android.view.textservice.SuggestionsInfo
import android.view.textservice.TextInfo
import org.furrysoftwarefoundation.fumokeyboard.bridge.LanguageData
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustIme

class FumoSpellCheckerService : SpellCheckerService() {
    private val checkerHolder = lazy {
        RustIme(applicationContext.createDeviceProtectedStorageContext())
    }
    private val checker: RustIme get() = checkerHolder.value

    override fun createSession(): Session = object : Session() {
        // Android may create a spell-check session before opening the IME.
        override fun onCreate() {
            LanguageData.request(applicationContext, locale ?: "en_US")
        }

        override fun onGetSuggestions(textInfo: TextInfo, suggestionsLimit: Int): SuggestionsInfo {
            val result = checker.spellcheck(locale ?: "en_US", textInfo.text, suggestionsLimit)
            val attributes = when {
                result.valid -> SuggestionsInfo.RESULT_ATTR_IN_THE_DICTIONARY
                result.hasRecommendedSuggestion -> SuggestionsInfo.RESULT_ATTR_LOOKS_LIKE_TYPO or SuggestionsInfo.RESULT_ATTR_HAS_RECOMMENDED_SUGGESTIONS
                result.suggestions.isNotEmpty() -> SuggestionsInfo.RESULT_ATTR_LOOKS_LIKE_TYPO
                else -> 0
            }
            return SuggestionsInfo(
                attributes,
                result.suggestions.toTypedArray(),
                textInfo.cookie,
                textInfo.sequence
            )
        }
    }

    override fun onDestroy() {
        if (checkerHolder.isInitialized()) checker.close()
        super.onDestroy()
    }
}
