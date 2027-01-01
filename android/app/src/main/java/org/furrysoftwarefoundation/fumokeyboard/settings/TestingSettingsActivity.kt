package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import com.composables.icons.materialsymbols.rounded.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.launch
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings

class TestingSettingsActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val context = LocalContext.current
        val preferences = remember { KeyboardPreferences(context.applicationContext) }
        val settings by preferences.settings.collectAsState(initial = KeyboardSettings())
        val scope = rememberCoroutineScope()
        val save: ((KeyboardSettings) -> KeyboardSettings) -> Unit = { transform ->
            scope.launch { preferences.update(transform) }
        }
        SettingsPageScaffold(title = getString(R.string.ui_testing_debugging), onBack = { finish() }) {
            item { KeyboardTestPanel() }
            item {
                SettingsGroup {
                    SettingsLink(getString(R.string.ui_share_keyboard_diagnostics),getString(R.string.ui_keyboard_diagnostics_summary),
                        com.composables.icons.materialsymbols.MaterialSymbols.Rounded.Settings) {
                        scope.launch {
                            val report=kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                                org.furrysoftwarefoundation.fumokeyboard.bridge.KeyboardDiagnostics.report(context)
                            }
                            startActivity(android.content.Intent.createChooser(android.content.Intent(android.content.Intent.ACTION_SEND)
                                .setType("text/plain").putExtra(android.content.Intent.EXTRA_TEXT,report),getString(R.string.ui_share_keyboard_diagnostics)))
                        }
                    }
                }
            }
            item {
                SettingsGroup {
                    SwitchRow(
                        getString(R.string.ui_show_hit_test_borders),
                        settings.showHitTestBorders,
                        summary = getString(R.string.ui_outline_each_key_s_touch_area_gaps_between_keys_stay_inactive),
                    ) { value -> save { it.copy(showHitTestBorders = value) } }
                }
            }
        }
    }
}
