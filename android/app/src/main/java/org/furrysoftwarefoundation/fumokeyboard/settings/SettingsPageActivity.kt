package org.furrysoftwarefoundation.fumokeyboard.settings

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.Composable
import org.furrysoftwarefoundation.fumokeyboard.ui.theme.FumoKeyboardTheme

/** Each submenu owns its screen; Android owns the activity back stack. */
abstract class SettingsPageActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent { FumoKeyboardTheme { Page() } }
    }

    @Composable
    protected abstract fun Page()
}
