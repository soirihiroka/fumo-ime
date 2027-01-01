package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.i18n.formatUiPercent
import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.material3.IconButton
import androidx.compose.material3.TextButton
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.sp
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
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardKeys
import org.furrysoftwarefoundation.fumokeyboard.core.ShortcutKey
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
        val keys = settings.keyboardKeys
        fun saveKeys(change: KeyboardKeys.() -> KeyboardKeys) {
            save { it.copy(keyboardKeys = it.keyboardKeys.change()) }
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
            item {
                SettingsGroup {
                    SwitchRow(getString(R.string.ui_number_row), keys.numberRow) { saveKeys { copy(numberRow = it) } }
                    SwitchRow(getString(R.string.ui_password_number_row), keys.passwordNumberRow) {
                        saveKeys { copy(passwordNumberRow = it) }
                    }
                    SwitchRow(getString(R.string.ui_emoji_key), keys.shortcut == ShortcutKey.EMOJI) {
                        saveKeys { copy(shortcut = if (it) ShortcutKey.EMOJI else ShortcutKey.NONE) }
                    }
                    SwitchRow(getString(R.string.ui_language_key), keys.shortcut == ShortcutKey.LANGUAGE) {
                        saveKeys { copy(shortcut = if (it) ShortcutKey.LANGUAGE else ShortcutKey.NONE) }
                    }
                    SwitchRow(getString(R.string.ui_comma_key), keys.comma) { saveKeys { copy(comma = it) } }
                    SwitchRow(getString(R.string.ui_period_key), keys.period) { saveKeys { copy(period = it) } }
                }
            }
            item {
                SettingsGroup {
                    SwitchRow(getString(R.string.ui_emoji_row), keys.emojiRow) { saveKeys { copy(emojiRow = it) } }
                    SwitchRow(getString(R.string.ui_symbols_emoji_row), keys.symbolsEmojiRow) {
                        saveKeys { copy(symbolsEmojiRow = it) }
                    }
                    Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainer).padding(16.dp)) {
                        val label = getString(R.string.ui_emoji_size)
                        Text("$label · " + formatUiPercent(keys.emojiScale.toDouble()))
                        EmojiSizePreview(keys.emojiScale)
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            @Composable
                            fun step(delta: Float, symbol: String) {
                                val target = (keys.emojiScale + delta).coerceIn(.75f, 1.35f)
                                val action = "$label " + formatUiPercent(target.toDouble())
                                IconButton(
                                    enabled = kotlin.math.abs(target - keys.emojiScale) > .001f,
                                    onClick = { saveKeys { copy(emojiScale = target) } },
                                    modifier = Modifier.semantics { contentDescription = action }
                                ) { Text(symbol, fontSize = 22.sp) }
                            }
                            step(-.05f, "−")
                            Slider(
                                keys.emojiScale, onValueChange = { saveKeys { copy(emojiScale = it) } },
                                valueRange = .75f..1.35f, steps = 11,
                                modifier = Modifier.weight(1f).semantics { contentDescription = label }
                            )
                            step(.05f, "+")
                        }
                        TextButton(
                            onClick = { saveKeys { copy(emojiScale = 1f) } },
                            enabled = kotlin.math.abs(keys.emojiScale - 1f) > .001f
                        ) { Text(getString(R.string.ui_reset_emoji_size)) }
                    }
                }
            }
        }
    }
}

@Composable
private fun EmojiSizePreview(scale: Float) {
    val animated by animateFloatAsState(scale, label = "emojiSize")
    val density = LocalDensity.current
    val size = (34 * animated * density.fontScale.coerceIn(.85f, 1.15f)).dp
    val samples = remember { listOf("😂", "❤️", "👍", "😭", "🥰", "🔥", "😊", "🙏", "🤣", "😍", "🎉", "😁") }
    BoxWithConstraints(Modifier.fillMaxWidth().height(68.dp).clearAndSetSemantics { }) {
        val count = (maxWidth / (size + 14.dp).coerceAtLeast(40.dp)).toInt().coerceIn(1, samples.size)
        Row(
            Modifier.fillMaxWidth().align(Alignment.Center),
            horizontalArrangement = Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically
        ) {
            val font = with(density) { size.toSp() }
            for (symbol in samples.take(count)) {
                Text(symbol, fontSize = font, lineHeight = font * 1.2f, maxLines = 1, softWrap = false)
            }
        }
    }
}
