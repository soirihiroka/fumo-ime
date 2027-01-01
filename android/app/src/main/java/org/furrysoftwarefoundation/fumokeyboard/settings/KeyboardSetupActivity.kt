package org.furrysoftwarefoundation.fumokeyboard.settings

import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.launch
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences

open class KeyboardSetupActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val preferences = remember { KeyboardPreferences(applicationContext) }
        val settings by preferences.settings.collectAsState(initial = null)
        val current = settings ?: return
        val editingId = intent.getStringExtra("keyboard_id")
        val layoutPicker =
            rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
                if (result.resultCode == RESULT_OK) {
                    setResult(RESULT_OK)
                    finish()
                }
            }
        KeyboardSetupScreen(
            initial = current.enabledKeyboards.find { it.id == editingId },
            enabled = current.enabledKeyboards,
            locale = current.enabledKeyboards.find { it.id == editingId }?.locale
                ?: intent.getStringExtra("keyboard_locale"),
            onSelectLocale = { locale ->
                layoutPicker.launch(
                    Intent(
                        this,
                        KeyboardLayoutActivity::class.java
                    ).putExtra("keyboard_locale", locale)
                )
            },
            onBack = { finish() },
            onDone = { profile ->
                lifecycleScope.launch {
                    preferences.update { old ->
                        val profiles = if (editingId == null) old.enabledKeyboards + profile
                        else old.enabledKeyboards.map { if (it.id == editingId) profile else it }
                        val updated = old.copy(enabledKeyboards = profiles.distinct())
                        if (old.activeKeyboardId == editingId) updated.selecting(profile) else updated
                    }
                    setResult(RESULT_OK)
                    finish()
                }
            },
        )
    }
}
