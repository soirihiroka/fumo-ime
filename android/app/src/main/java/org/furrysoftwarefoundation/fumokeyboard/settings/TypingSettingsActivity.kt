package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.launch
import org.furrysoftwarefoundation.fumokeyboard.data.BackspaceSwipeMode
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings

class TypingSettingsActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        val preferences = remember { KeyboardPreferences(context.applicationContext) }
        val settings by preferences.settings.collectAsState(initial = KeyboardSettings())
        val scope = rememberCoroutineScope()
        val save: ((KeyboardSettings) -> KeyboardSettings) -> Unit = { transform ->
            scope.launch { preferences.update(transform) }
        }
        val contactsPermission =
            rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
                save { it.copy(contactSuggestions = granted) }
            }
        SettingsPageScaffold(title = getString(R.string.ui_typing_suggestions), onBack = { finish() }) {
            item {
                SettingsGroup {
                    SwitchRow(getString(R.string.ui_swipe_typing), settings.swipeTyping) { value ->
                        save {
                            it.copy(
                                swipeTyping = value
                            )
                        }
                    }
                    SwitchRow(getString(R.string.ui_suggestions), settings.suggestions) { value ->
                        save {
                            it.copy(
                                suggestions = value
                            )
                        }
                    }
                    SwitchRow(getString(R.string.ui_next_word_suggestions), settings.nextWordSuggestions) { value ->
                        save { it.copy(nextWordSuggestions = value) }
                    }
                    SwitchRow(getString(R.string.ui_emoji_suggestions), settings.emojiSuggestions) { value ->
                        save { it.copy(emojiSuggestions = value) }
                    }
                    SwitchRow(getString(R.string.ui_auto_capitalization), settings.autoCapitalization) { value ->
                        save { it.copy(autoCapitalization = value) }
                    }
                    SwitchRow(getString(R.string.ui_double_space_period), settings.doubleSpacePeriod) { value ->
                        save { it.copy(doubleSpacePeriod = value) }
                    }
                    SwitchRow(getString(R.string.ui_block_potentially_offensive), settings.blockPotentiallyOffensive) { value ->
                        save { it.copy(blockPotentiallyOffensive = value) }
                    }
                    SwitchRow(getString(R.string.ui_auto_correction), settings.autoCorrection) { value ->
                        save {
                            it.copy(
                                autoCorrection = value
                            )
                        }
                    }
                    SwitchRow(
                        getString(R.string.ui_prefer_lowercase_suggestions),
                        settings.lowercaseSuggestions
                    ) { value -> save { it.copy(lowercaseSuggestions = value) } }
                }
            }
            item {
                SettingsGroup {
                    DropdownRow(
                        getString(R.string.ui_backspace_left_swipe),
                        listOf(
                            getString(R.string.ui_characters) to BackspaceSwipeMode.CHARACTERS,
                            getString(R.string.ui_words) to BackspaceSwipeMode.WORDS
                        ),
                        settings.backspaceSwipeMode
                    ) { value ->
                        save { it.copy(backspaceSwipeMode = value) }
                    }
                }
            }
            item {
                SettingsGroup {
                    SwitchRow(
                        getString(R.string.ui_personalized_learning),
                        settings.personalization
                    ) { value -> save { it.copy(personalization = value) } }
                    SwitchRow(getString(R.string.ui_suggest_contact_names), settings.contactSuggestions) { value ->
                        if (!value) save { it.copy(contactSuggestions = false) }
                        else if (context.checkSelfPermission(android.Manifest.permission.READ_CONTACTS) == PackageManager.PERMISSION_GRANTED) save {
                            it.copy(
                                contactSuggestions = true
                            )
                        }
                        else contactsPermission.launch(android.Manifest.permission.READ_CONTACTS)
                    }
                }
            }
        }
    }
}
