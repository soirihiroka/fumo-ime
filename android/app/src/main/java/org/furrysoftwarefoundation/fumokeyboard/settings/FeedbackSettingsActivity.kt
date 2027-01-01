package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.i18n.formatUiPercent
import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberSliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.furrysoftwarefoundation.fumokeyboard.audio.KeySound
import org.furrysoftwarefoundation.fumokeyboard.audio.KeySoundPlayer
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings

class FeedbackSettingsActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        val preferences = remember { KeyboardPreferences(context.applicationContext) }
        val settings by preferences.settings.collectAsState(initial = KeyboardSettings())
        val player = remember { KeySoundPlayer(context.applicationContext) }
        DisposableEffect(player) { onDispose { player.close() } }
        val scope = rememberCoroutineScope()
        val save: ((KeyboardSettings) -> KeyboardSettings) -> Unit = { transform ->
            scope.launch { preferences.update(transform) }
        }
        SettingsPageScaffold(title = getString(R.string.ui_sound_vibration), onBack = { finish() }) {
            item {
                SettingsGroup {
                    SwitchRow(
                        getString(R.string.ui_sound_on_keypress), settings.sound
                    ) { value -> save { it.copy(sound = value) } }
                    SwitchRow(getString(R.string.ui_vibrate_on_keypress), settings.vibration) { value ->
                        save {
                            it.copy(
                                vibration = value
                            )
                        }
                    }
                }
            }
            item {
                SettingsGroup {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .background(MaterialTheme.colorScheme.surfaceContainer)
                            .padding(20.dp)
                    ) {
                        Text(
                            getString(R.string.ui_keypress_volume_1_s, formatUiPercent(settings.soundVolume.toDouble())),
                            style = MaterialTheme.typography.titleMedium
                        )
                        Slider(
                            state = rememberSliderState(
                                settings.soundVolume, 0, trackRange = 0f..1f
                            ),
                            modifier = Modifier,
                            enabled = true,
                            onValueChange = { value -> save { it.copy(soundVolume = value) } },
                            onValueChangeFinished = {
                                player.play(
                                    settings.keySound, settings.soundVolume, preview = true
                                )
                            },
                            colors = SliderDefaults.colors(),
                            interactionSource = remember { MutableInteractionSource() })
                        Text(
                            getString(R.string.ui_previews_play_even_when_keypress_sound_is_off_silent_a_36f5542e),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
            }
            item {
                SettingsGroup {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .background(MaterialTheme.colorScheme.surfaceContainer)
                            .padding(20.dp)
                            .selectableGroup()
                    ) {
                        Text(getString(R.string.ui_key_sound), style = MaterialTheme.typography.titleMedium)
                        Text(
                            getString(R.string.ui_choose_a_sound_then_tap_preview_to_listen),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                        KeySound.entries.forEach { sound ->
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .selectable(
                                        settings.keySound == sound,
                                        role = Role.RadioButton,
                                        onClick = { save { it.copy(keySound = sound) } })
                                    .padding(vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                RadioButton(selected = settings.keySound == sound, onClick = null)
                                Column(
                                    Modifier
                                        .weight(1f)
                                        .padding(horizontal = 12.dp)
                                ) {
                                    Text(getString(sound.label), style = MaterialTheme.typography.titleSmall)
                                    Text(
                                        getString(sound.description),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant
                                    )
                                }
                                TextButton(onClick = {
                                    player.play(
                                        sound, settings.soundVolume, preview = true
                                    )
                                }, modifier = Modifier.semantics {
                                    contentDescription = getString(R.string.ui_preview_1_s, getString(sound.label))
                                }) {
                                    Text(getString(R.string.ui_preview))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
