package org.furrysoftwarefoundation.fumokeyboard

import androidx.compose.runtime.Composable
import org.furrysoftwarefoundation.fumokeyboard.settings.SettingsApp
import org.furrysoftwarefoundation.fumokeyboard.settings.SettingsPageActivity

class MainActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        SettingsApp()
    }
}
