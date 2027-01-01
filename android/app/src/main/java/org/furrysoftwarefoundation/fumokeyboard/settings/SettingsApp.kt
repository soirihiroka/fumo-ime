package org.furrysoftwarefoundation.fumokeyboard.settings

import android.content.Intent
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import com.composables.icons.materialsymbols.MaterialSymbols
import com.composables.icons.materialsymbols.rounded.Edit
import com.composables.icons.materialsymbols.rounded.Image
import com.composables.icons.materialsymbols.rounded.Keyboard
import com.composables.icons.materialsymbols.rounded.Language
import com.composables.icons.materialsymbols.rounded.Palette
import com.composables.icons.materialsymbols.rounded.Settings
import com.composables.icons.materialsymbols.rounded.Volume_up
import org.furrysoftwarefoundation.fumokeyboard.R

@Composable
fun SettingsApp() {
    val context = LocalContext.current
    val strings = LocalResources.current
    val setup = rememberKeyboardSetupState()
    SettingsPageScaffold(title = stringResource(R.string.app_name)) {
        if (!setup.enabled || !setup.selected) item {
            SettingsGroup {
                SettingsLink(
                    strings.getString(R.string.ui_set_up_your_keyboard), strings.getString(R.string.ui_enable_and_select_fumo),
                    MaterialSymbols.Rounded.Keyboard
                ) { context.startActivity(Intent(context, KeyboardActivationActivity::class.java)) }
            }
        }
        item {
            SettingsGroup {
                SettingsLink(
                    strings.getString(R.string.ui_languages_input),
                    strings.getString(R.string.ui_keyboards_dictionary_voice),
                    MaterialSymbols.Rounded.Language
                ) { context.startActivity(Intent(context, InputSettingsActivity::class.java)) }
            }
        }
        item {
            SettingsGroup {
                SettingsLink(
                    strings.getString(R.string.ui_typing_suggestions),
                    strings.getString(R.string.ui_swipe_typing_suggestions),
                    MaterialSymbols.Rounded.Edit
                ) { context.startActivity(Intent(context, TypingSettingsActivity::class.java)) }
                SettingsLink(
                    strings.getString(R.string.ui_appearance),
                    strings.getString(R.string.ui_theme_key_effect_swipe_trail),
                    MaterialSymbols.Rounded.Palette
                ) { context.startActivity(Intent(context, AppearanceSettingsActivity::class.java)) }
                SettingsLink(
                    strings.getString(R.string.ui_sound_vibration),
                    strings.getString(R.string.ui_key_sounds_volume_vibration),
                    MaterialSymbols.Rounded.Volume_up
                ) { context.startActivity(Intent(context, FeedbackSettingsActivity::class.java)) }
            }
        }
        item {
            SettingsGroup {
                SettingsLink(
                    strings.getString(R.string.ui_stickers),
                    strings.getString(R.string.ui_sticker_library),
                    MaterialSymbols.Rounded.Image
                ) {
                    context.startActivity(
                        Intent(
                            context,
                            org.furrysoftwarefoundation.fumokeyboard.StickerLibraryActivity::class.java
                        )
                    )
                }
                SettingsLink(
                    strings.getString(R.string.ui_testing_debugging),
                    strings.getString(R.string.ui_debug_typing_touch_areas),
                    MaterialSymbols.Rounded.Settings
                ) { context.startActivity(Intent(context, TestingSettingsActivity::class.java)) }
            }
        }
    }
}
