package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.Intent
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext

class KeyboardActivationActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        val setup = rememberKeyboardSetupState()
        LaunchedEffect(setup.enabled, setup.selected) {
            if (setup.enabled && setup.selected) finish()
        }
        SettingsPageScaffold(title = getString(R.string.ui_set_up_your_keyboard), onBack = { finish() }) {
            item {
                KeyboardActivationScreen(
                    setup,
                    onEnable = { context.startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) },
                    onSelect = {
                        context.getSystemService(InputMethodManager::class.java)
                            .showInputMethodPicker()
                    },
                    onDone = { finish() })
            }
        }
    }
}
