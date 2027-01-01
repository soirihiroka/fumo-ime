package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.Intent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.launch
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings

class KeyboardsActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        val preferences = remember { KeyboardPreferences(context.applicationContext) }
        val settings by preferences.settings.collectAsState(initial = KeyboardSettings())
        val scope = rememberCoroutineScope()
        val save: ((KeyboardSettings) -> KeyboardSettings) -> Unit = { transform ->
            scope.launch { preferences.update(transform) }
        }
        SettingsPageScaffold(title = getString(R.string.ui_keyboards), onBack = { finish() }) {
            item {
                EnabledKeyboardsEditor(
                    settings, save,
                    onAdd = {
                        context.startActivity(
                            Intent(
                                context,
                                KeyboardSetupActivity::class.java
                            )
                        )
                    },
                    onEdit = {
                        context.startActivity(
                            Intent(
                                context,
                                KeyboardSetupActivity::class.java
                            ).putExtra("keyboard_id", it.id)
                        )
                    })
            }
        }
    }
}
