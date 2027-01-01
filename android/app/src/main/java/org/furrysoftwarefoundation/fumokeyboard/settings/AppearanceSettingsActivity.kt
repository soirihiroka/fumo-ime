package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.i18n.formatUiPercent
import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardProfile
import org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle
import org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode
import org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode
import org.furrysoftwarefoundation.fumokeyboard.core.SwipeTrailColor
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings

class AppearanceSettingsActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        val preferences = remember { KeyboardPreferences(context.applicationContext) }
        val settings by preferences.settings.collectAsState(initial = KeyboardSettings())
        val previewLayout = remember { KeyboardProfile.alphabet("en_US", "qwerty", org.furrysoftwarefoundation.fumokeyboard.core.LetterCase.UPPER) }
        val scope = rememberCoroutineScope()
        val save: ((KeyboardSettings) -> KeyboardSettings) -> Unit = { transform ->
            scope.launch { preferences.update(transform) }
        }
        SettingsPageScaffold(title = getString(R.string.ui_appearance), onBack = { finish() }) {
            item {
                SettingsGroup {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .background(MaterialTheme.colorScheme.surfaceContainer)
                            .padding(16.dp)
                    ) {
                        Text(getString(R.string.ui_theme), style = MaterialTheme.typography.titleMedium)
                        ChoiceRow(
                            listOf(
                                getString(R.string.ui_system) to "system",
                                getString(R.string.ui_light) to "light",
                                getString(R.string.ui_dark) to "dark"
                            ),
                            if (settings.followSystemTheme) "system" else if (settings.darkTheme) "dark" else "light"
                        ) { theme ->
                            save {
                                it.copy(
                                    followSystemTheme = theme == "system",
                                    darkTheme = theme == "dark"
                                )
                            }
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
                            .padding(16.dp)
                    ) {
                        Text(getString(R.string.ui_key_effect), style = MaterialTheme.typography.titleMedium)
                        Text(
                            getString(R.string.ui_tap_the_keys_to_try_it), style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                        RustEffectPreview(
                            previewLayout,
                            settings.keyEffectStyle,
                            settings.keyPreview
                        )
                        KeyEffectStyle.entries.chunked(3).forEach { styles ->
                            ChoiceRow(
                                styles.map { getString(when (it) {
                                    KeyEffectStyle.NONE -> R.string.ui_none
                                    KeyEffectStyle.HIGHLIGHT -> R.string.ui_highlight
                                    KeyEffectStyle.BOUNCE -> R.string.ui_bounce
                                    KeyEffectStyle.RIPPLE -> R.string.ui_ripple
                                    KeyEffectStyle.GLOW -> R.string.ui_glow
                                    KeyEffectStyle.SPARKLE -> R.string.ui_sparkle
                                }) to it },
                                settings.keyEffectStyle
                            ) { value ->
                                save { it.copy(keyEffectStyle = value) }
                            }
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
                            .padding(16.dp)
                    ) {
                        Text(getString(R.string.ui_swipe_trail), style = MaterialTheme.typography.titleMedium)
                        RustTrailPreview(
                            settings.swipeTrailColor,
                            settings.swipeTrailThickness,
                            settings.swipeTrailTaper,
                            settings.swipeTrailHead,
                            settings.swipeTrailGlow
                        )
                        val preset = when {
                            settings.swipeTrailHead && settings.swipeTrailGlow -> "glow"
                            settings.swipeTrailHead -> "ribbon"
                            !settings.swipeTrailGlow -> "minimal"
                            else -> "custom"
                        }
                        ChoiceRow(
                            listOf(
                                getString(R.string.ui_glow) to "glow",
                                getString(R.string.ui_ribbon) to "ribbon",
                                getString(R.string.ui_minimal) to "minimal"
                            ), preset
                        ) { value ->
                            save {
                                it.copy(
                                    swipeTrailHead = value != "minimal",
                                    swipeTrailGlow = value == "glow"
                                )
                            }
                        }
                        SwitchRow(getString(R.string.ui_head_effect), settings.swipeTrailHead) { value ->
                            save {
                                it.copy(
                                    swipeTrailHead = value
                                )
                            }
                        }
                        SwitchRow(getString(R.string.ui_glow_effect), settings.swipeTrailGlow) { value ->
                            save {
                                it.copy(
                                    swipeTrailGlow = value
                                )
                            }
                        }
                        ChoiceRow(
                            listOf(
                                getString(R.string.ui_theme) to "THEME",
                                getString(R.string.ui_blue) to "BLUE",
                                getString(R.string.ui_pink) to "PINK",
                                getString(R.string.ui_teal) to "TEAL"
                            ), settings.swipeTrailColor.name
                        ) { value ->
                            save { it.copy(swipeTrailColor = SwipeTrailColor.valueOf(value)) }
                        }
                        Text(
                            getString(R.string.ui_thickness_1_d, settings.swipeTrailThickness.toInt()),
                            style = MaterialTheme.typography.labelLarge
                        )
                        Slider(
                            settings.swipeTrailThickness,
                            onValueChange = { value -> save { it.copy(swipeTrailThickness = value) } },
                            valueRange = 2f..12f,
                            steps = 9,
                            modifier = Modifier.semantics {
                                contentDescription = getString(R.string.ui_swipe_trail_thickness)
                            })
                        Text(
                            getString(R.string.ui_width_shrink_1_s, formatUiPercent(settings.swipeTrailTaper.toDouble())),
                            style = MaterialTheme.typography.labelLarge
                        )
                        Slider(
                            settings.swipeTrailTaper,
                            onValueChange = { value -> save { it.copy(swipeTrailTaper = value) } },
                            valueRange = 0f..1f,
                            steps = 9,
                            modifier = Modifier.semantics {
                                contentDescription = getString(R.string.ui_swipe_trail_width_shrink)
                            })
                    }
                }
            }
            item {
                SettingsGroup {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .background(MaterialTheme.colorScheme.surfaceContainer)
                            .padding(16.dp)
                    ) {
                        Text(getString(R.string.ui_keyboard_height_1_s, formatUiPercent(settings.heightScale.toDouble())))
                        Slider(
                            settings.heightScale,
                            onValueChange = { value -> save { it.copy(heightScale = value) } },
                            valueRange = .75f..1.4f
                        )
                    }
                    Column(Modifier.fillMaxWidth().padding(16.dp)) {
                        Text(getString(R.string.ui_tablet_layout), style = MaterialTheme.typography.titleMedium)
                        Text(getString(R.string.tablet_layout_modes_explanation),
                            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        ChoiceRow(listOf(getString(R.string.ui_automatic) to TabletLayoutMode.AUTO,
                            getString(R.string.tablet_layout_full_width) to TabletLayoutMode.FULL_WIDTH, getString(R.string.ui_split) to TabletLayoutMode.SPLIT,
                            getString(R.string.ui_desktop) to TabletLayoutMode.DESKTOP), settings.tabletLayoutMode) { mode ->
                            save {it.copy(tabletLayoutMode = mode)}
                        }
                    }
                    SwitchRow(
                        getString(R.string.ui_split_in_landscape),
                        settings.splitLandscape
                    ) { value -> save { it.copy(splitLandscape = value) } }
                    Column(Modifier.fillMaxWidth().padding(16.dp)) {
                        Text(getString(R.string.one_handed_mode), style = MaterialTheme.typography.titleMedium)
                        ChoiceRow(listOf(getString(R.string.one_handed_off) to OneHandedMode.OFF,
                            getString(R.string.one_handed_left) to OneHandedMode.LEFT,
                            getString(R.string.one_handed_right) to OneHandedMode.RIGHT), settings.oneHandedMode) { mode ->
                            save { it.copy(oneHandedMode = mode) }
                        }
                    }
                    SwitchRow(getString(R.string.ui_key_preview), settings.keyPreview) { value ->
                        save {
                            it.copy(
                                keyPreview = value
                            )
                        }
                    }
                }
            }
        }
    }
}
