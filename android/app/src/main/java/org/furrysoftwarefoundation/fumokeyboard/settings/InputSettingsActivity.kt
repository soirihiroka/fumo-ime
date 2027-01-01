package org.furrysoftwarefoundation.fumokeyboard.settings

import com.composables.icons.materialsymbols.rounded.Language
import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.Intent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import com.composables.icons.materialsymbols.MaterialSymbols
import com.composables.icons.materialsymbols.rounded.Keyboard
import com.composables.icons.materialsymbols.rounded.Menu_book
import com.composables.icons.materialsymbols.rounded.Mic
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings

class InputSettingsActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        val preferences = remember { KeyboardPreferences(context.applicationContext) }
        val settings by preferences.settings.collectAsState(initial = KeyboardSettings())
        SettingsPageScaffold(title = getString(R.string.ui_languages_input), onBack = { finish() }) {
            item {
                SettingsGroup {
                    SettingsLink(
                        getString(R.string.ui_app_language),
                        getString(R.string.ui_choose_the_language_used_in_menus_and_settings),
                        MaterialSymbols.Rounded.Language
                    ) {
                        context.startActivity(Intent(android.provider.Settings.ACTION_APP_LOCALE_SETTINGS,
                            android.net.Uri.parse("package:" + context.packageName)))
                    }
                }
            }
            item {
                SettingsGroup {
                    SettingsLink(
                        getString(R.string.ui_keyboards),
                        settings.enabledKeyboards.joinToString(" · ") { it.label },
                        MaterialSymbols.Rounded.Keyboard
                    ) { context.startActivity(Intent(context, KeyboardsActivity::class.java)) }
                    SettingsLink(
                        getString(R.string.ui_personal_dictionary),
                        getString(R.string.ui_words_and_shortcuts_for_each_language),
                        MaterialSymbols.Rounded.Menu_book
                    ) {
                        context.startActivity(
                            Intent(
                                context,
                                DictionaryLanguagesActivity::class.java
                            )
                        )
                    }
                    SettingsLink(
                        getString(R.string.ui_voice_typing),
                        getString(R.string.ui_download_and_choose_a_speech_model),
                        MaterialSymbols.Rounded.Mic
                    ) {
                        context.startActivity(
                            Intent(
                                context,
                                org.furrysoftwarefoundation.fumokeyboard.SpeechModelsActivity::class.java
                            )
                        )
                    }
                }
            }
        }
    }
}
