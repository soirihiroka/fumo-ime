package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.Intent
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import com.composables.icons.materialsymbols.MaterialSymbols
import com.composables.icons.materialsymbols.rounded.Menu_book
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard

class DictionaryLanguagesActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        SettingsPageScaffold(title = getString(R.string.ui_personal_dictionary), onBack = { finish() }) {
            item {
                Text(
                    getString(R.string.ui_personal_words_are_shared_by_all_layouts_of_a_language_be258b6c),
                    style = MaterialTheme.typography.bodyMedium
                )
            }
            item {
                SettingsGroup {
                    EnabledKeyboard.available.distinctBy { it.locale }.forEach { profile ->
                        SettingsLink(
                            profile.name, when (profile.language) {
                                InputLanguage.LATIN -> getString(R.string.ui_words_and_optional_shortcuts)
                                InputLanguage.JAPANESE -> getString(R.string.ui_words_and_kana_readings)
                                InputLanguage.CHINESE -> getString(R.string.ui_words_and_pinyin_readings)
                                InputLanguage.KOREAN -> getString(R.string.ui_words_and_hangul_readings)
                            }, MaterialSymbols.Rounded.Menu_book
                        ) {
                            context.startActivity(
                                Intent(
                                    context,
                                    PersonalDictionaryActivity::class.java
                                ).putExtra("dictionary_locale", profile.locale)
                            )
                        }
                    }
                }
            }
        }
    }
}
