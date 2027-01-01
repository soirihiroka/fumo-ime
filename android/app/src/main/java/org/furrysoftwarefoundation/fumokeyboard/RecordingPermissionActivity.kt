package org.furrysoftwarefoundation.fumokeyboard

import org.furrysoftwarefoundation.fumokeyboard.R
import android.Manifest
import android.content.pm.PackageManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.furrysoftwarefoundation.fumokeyboard.ui.theme.FumoKeyboardTheme

class RecordingPermissionActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            finish()
            return
        }
        enableEdgeToEdge()
        setContent {
            FumoKeyboardTheme {
                var message by remember { mutableStateOf(getString(R.string.ui_allow_the_microphone_to_transcribe_speech_on_this_device)) }
                val launcher =
                    rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
                        if (granted) finish()
                        else message = getString(R.string.ui_microphone_permission_was_denied_you_can_try_again)
                    }
                Scaffold { padding ->
                    Column(
                        Modifier
                            .fillMaxSize()
                            .padding(padding)
                            .padding(24.dp),
                        verticalArrangement = Arrangement.spacedBy(20.dp)
                    ) {
                        Text(getString(R.string.ui_voice_typing), style = MaterialTheme.typography.headlineMedium)
                        Text(message)
                        Button(onClick = { launcher.launch(Manifest.permission.RECORD_AUDIO) }) {
                            Text(
                                getString(R.string.ui_enable_microphone)
                            )
                        }
                        TextButton(onClick = { finish() }) { Text(getString(R.string.ui_return_to_keyboard)) }
                    }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) finish()
    }
}
