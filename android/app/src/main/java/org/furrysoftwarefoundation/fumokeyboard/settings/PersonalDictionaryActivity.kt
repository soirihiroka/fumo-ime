package org.furrysoftwarefoundation.fumokeyboard.settings

import androidx.compose.runtime.Composable
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard

class PersonalDictionaryActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val dictionary = EnabledKeyboard.available.first {
            it.locale == (intent.getStringExtra("dictionary_locale") ?: "en_US")
        }
        SettingsPageScaffold(title = dictionary.name, onBack = { finish() }) {
            item { PersonalDictionaryEditor(dictionary) }
        }
    }
}
