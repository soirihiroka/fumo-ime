package org.furrysoftwarefoundation.fumokeyboard.settings

import androidx.compose.ui.platform.LocalResources
import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** Android activation is separate from language/layout configuration. */
@Composable
internal fun KeyboardActivationScreen(
    state: KeyboardSetupState,
    onEnable: () -> Unit,
    onSelect: () -> Unit,
    onDone: () -> Unit,
) {
    val strings = LocalResources.current
    Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
        Card {
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                Text(strings.getString(R.string.ui_1_enable_keyboard), style = MaterialTheme.typography.titleLarge)
                Text(if (state.enabled) strings.getString(R.string.ui_fumo_is_enabled) else strings.getString(R.string.ui_turn_on_fumo_in_android_s_keyboard_settings))
                Button(onClick = onEnable, enabled = !state.enabled) {
                    Text(if (state.enabled) strings.getString(R.string.ui_enabled) else strings.getString(R.string.ui_enable_keyboard))
                }
            }
        }
        Card {
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                Text(strings.getString(R.string.ui_2_choose_keyboard), style = MaterialTheme.typography.titleLarge)
                Text(if (state.selected) strings.getString(R.string.ui_fumo_is_your_current_keyboard) else strings.getString(R.string.ui_select_fumo_as_your_current_keyboard))
                Button(onClick = onSelect, enabled = state.enabled && !state.selected) {
                    Text(if (state.selected) strings.getString(R.string.ui_selected) else strings.getString(R.string.ui_choose_keyboard))
                }
            }
        }
        if (state.enabled && state.selected) {
            Text(strings.getString(R.string.ui_you_re_ready_to_type_languages_and_layouts_are_availab_6dd52647))
            Button(onClick = onDone) { Text(strings.getString(R.string.ui_done)) }
        }
    }
}
