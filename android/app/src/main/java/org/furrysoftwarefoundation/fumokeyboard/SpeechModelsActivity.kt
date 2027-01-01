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
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.furrysoftwarefoundation.fumokeyboard.settings.SettingsBackButton
import org.furrysoftwarefoundation.fumokeyboard.speech.SpeechDownloadService
import org.furrysoftwarefoundation.fumokeyboard.speech.SpeechRepository
import org.furrysoftwarefoundation.fumokeyboard.ui.theme.FumoKeyboardTheme
import uniffi.ime_core.Language
import uniffi.ime_speech.Backend
import uniffi.ime_speech.ModelId
import uniffi.ime_speech.Precision

class SpeechModelsActivity : ComponentActivity() {
    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val repository = SpeechRepository.get(this)
        repository.checkAccelerators()
        setContent {
            val state by repository.state.collectAsState()
            var pendingDownload by remember { mutableStateOf<ModelId?>(null) }
            var notificationDownload by rememberSaveable { mutableStateOf<String?>(null) }
            val notificationPermission =
                rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
                    notificationDownload?.let { name ->
                        SpeechDownloadService.start(
                            this,
                            ModelId.valueOf(name)
                        )
                    }
                    notificationDownload = null
                }
            val startDownload: (ModelId) -> Unit = { model ->
                if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) {
                    SpeechDownloadService.start(this, model)
                } else {
                    notificationDownload = model.name
                    notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            }
            val requestDownload: (ModelId) -> Unit = { model ->
                if (repository.modelLicenseAccepted) startDownload(model)
                else pendingDownload = model
            }
            val license = remember {
                assets.open(getString(R.string.ui_moonshine_streaming_license)).bufferedReader().use { it.readText() }
            }
            FumoKeyboardTheme {
                pendingDownload?.let { model ->
                    AlertDialog(
                        onDismissRequest = { pendingDownload = null },
                        title = { Text(getString(R.string.ui_moonshine_streaming_model_license)) },
                        text = {
                            Text(
                                license,
                                modifier = Modifier.verticalScroll(rememberScrollState())
                            )
                        },
                        confirmButton = {
                            TextButton(onClick = {
                                repository.acceptModelLicense()
                                pendingDownload = null
                                startDownload(model)
                            }) { Text(getString(R.string.ui_agree_and_download)) }
                        },
                        dismissButton = {
                            TextButton(onClick = {
                                pendingDownload = null
                            }) { Text(getString(R.string.ui_cancel)) }
                        },
                    )
                }
                Scaffold(topBar = {
                    TopAppBar(title = { Text(getString(R.string.ui_voice_typing)) }, navigationIcon = {
                        SettingsBackButton(onClick = { finish() })
                    })
                }) { padding ->
                    LazyColumn(
                        Modifier
                            .fillMaxSize()
                            .padding(padding),
                        contentPadding = PaddingValues(16.dp),
                        verticalArrangement = Arrangement.spacedBy(16.dp)
                    ) {
                        item { Text(getString(R.string.ui_download_a_model_for_on_device_voice_typing_audio_is_p_a1f4766f)) }
                        item {
                            Text(getString(R.string.ui_processing), style = MaterialTheme.typography.titleMedium)
                            for (backend in Backend.entries) {
                                val available = backend == Backend.AUTO || backend in state.backends
                                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                                    RadioButton(
                                        selected = state.backend == backend, enabled = available,
                                        onClick = { repository.selectBackend(backend) })
                                    TextButton(
                                        onClick = { repository.selectBackend(backend) },
                                        enabled = available
                                    ) {
                                        Text(
                                            when (backend) {
                                                Backend.AUTO -> getString(R.string.ui_automatic_follows_model_precision)
                                                Backend.CPU -> getString(R.string.ui_cpu_fp32)
                                                Backend.ONNX -> getString(R.string.ui_onnx_runtime_fast_int8_cpu)
                                                Backend.QNN -> getString(R.string.qnn_experimental_backend, getString(R.string.qnn_backend))
                                                Backend.HEXAGON -> when {
                                                    state.npuChecking -> getString(R.string.ui_npu_checking_hexagon)
                                                    available -> getString(R.string.ui_npu_hexagon_cpu_experimental)
                                                    else -> getString(R.string.ui_npu_hexagon_unavailable)
                                                }

                                                Backend.VULKAN -> when {
                                                    state.gpuChecking -> getString(R.string.ui_gpu_checking_vulkan)
                                                    available -> getString(R.string.ui_gpu_vulkan)
                                                    else -> getString(R.string.ui_gpu_vulkan_unavailable)
                                                }
                                            }
                                        )
                                    }
                                }
                            }
                            Text(
                                getString(R.string.qnn_auto_cpu_default),
                                style = MaterialTheme.typography.bodySmall
                            )
                            if (state.backend == Backend.QNN) {
                                Text(
                                    getString(R.string.qnn_experimental_explanation),
                                    style = MaterialTheme.typography.bodySmall
                                )
                                Text(
                                    getString(R.string.qnn_cpu_fallback),
                                    style = MaterialTheme.typography.bodySmall
                                )
                            } else {
                                Text(
                                    when {
                                        state.gpuChecking -> getString(R.string.ui_testing_vulkan_compute_support)
                                        Backend.VULKAN in state.backends -> getString(R.string.ui_vulkan_compute_test_passed_fp32_automatic_mode_retries_3b838bb3)
                                        state.backend == Backend.VULKAN -> getString(R.string.ui_vulkan_initialization_failed_select_cpu_or_automatic_t_859c6295)
                                        else -> getString(R.string.ui_vulkan_initialization_failed_fp32_automatic_mode_uses_the_cpu)
                                    }, style = MaterialTheme.typography.bodySmall
                                )
                                if (state.gpuDetails.isNotBlank()) SelectionContainer {
                                    Text(state.gpuDetails, style = MaterialTheme.typography.bodySmall)
                                }
                                Text(
                                    getString(R.string.ui_hexagon_uses_int8_encoder_feed_forward_layers_with_flo_ff2101f4),
                                    style = MaterialTheme.typography.bodySmall
                                )
                                Text(
                                    getString(R.string.ui_fp16_is_not_enabled_for_moonshine_in_this_build_int8_r_2906138f),
                                    style = MaterialTheme.typography.bodySmall
                                )
                                if (state.npuDetails.isNotBlank()) SelectionContainer {
                                    Text(state.npuDetails, style = MaterialTheme.typography.bodySmall)
                                }
                            }
                            if (state.capabilityDetails.isNotBlank()) {
                                var expanded by remember { mutableStateOf(false) }
                                TextButton(onClick = {
                                    expanded = !expanded
                                }) { Text(if (expanded) getString(R.string.ui_hide_driver_capabilities) else getString(R.string.ui_show_driver_capabilities)) }
                                if (expanded) SelectionContainer {
                                    Text(
                                        state.capabilityDetails,
                                        style = MaterialTheme.typography.bodySmall
                                    )
                                }
                            }
                        }
                        if (state.message.isNotBlank()) item {
                            Text(
                                state.message,
                                color = MaterialTheme.colorScheme.error
                            )
                        }
                        for (language in Language.entries) {
                            item(key = language.name) {
                                Text(
                                    when (language) {
                                        Language.LATIN -> getString(R.string.ui_english)
                                        Language.JAPANESE -> getString(R.string.ui_japanese)
                                        Language.CHINESE -> getString(R.string.ui_chinese_mandarin)
                                        Language.KOREAN -> getString(R.string.ui_korean)
                                    }, style = MaterialTheme.typography.titleLarge
                                )
                            }
                            items(
                                state.models.filter { language in it.languages },
                                key = { it.id }) { model ->
                                Card(Modifier.fillMaxWidth()) {
                                    Column(
                                        Modifier
                                            .fillMaxWidth()
                                            .padding(16.dp),
                                        verticalArrangement = Arrangement.spacedBy(8.dp)
                                    ) {
                                        Text(
                                            model.name,
                                            style = MaterialTheme.typography.titleMedium
                                        )
                                        Text(model.languages.joinToString {
                                            when (it) {
                                                Language.LATIN -> getString(R.string.ui_english); Language.JAPANESE -> getString(R.string.ui_japanese); Language.CHINESE -> getString(R.string.ui_chinese); Language.KOREAN -> getString(R.string.ui_korean)
                                            }
                                        })
                                        Text(getString(R.string.ui_1_d_mb_2_s, model.downloadBytes.toLong() / 1_000_000, model.license))
                                        var precisionMenu by remember(state.backend) { mutableStateOf(false) }
                                        val precision = state.precision[model.id] ?: Precision.AUTO
                                        if (state.backend == Backend.QNN) {
                                            Text(
                                                getString(
                                                    if (model.id == ModelId.ENGLISH_TINY) R.string.qnn_managed_precision
                                                    else R.string.qnn_cpu_fallback
                                                ),
                                                style = MaterialTheme.typography.bodySmall
                                            )
                                        } else {
                                            Box {
                                                TextButton(onClick = {
                                                    precisionMenu = true
                                                }) { Text(getString(R.string.ui_precision_1_s, precision.label(this@SpeechModelsActivity))) }
                                                DropdownMenu(
                                                    expanded = precisionMenu,
                                                    onDismissRequest = { precisionMenu = false }) {
                                                    for (option in Precision.entries) DropdownMenuItem(
                                                        text = { Text(option.label(this@SpeechModelsActivity)) },
                                                        enabled = state.precisionAvailable(option),
                                                        onClick = {
                                                            repository.selectPrecision(
                                                                model.id,
                                                                option
                                                            ); precisionMenu = false
                                                        },
                                                    )
                                                }
                                            }
                                            if (!state.precisionAvailable(precision)) Text(
                                                getString(R.string.ui_this_precision_is_unavailable_with_the_selected_proces_34b75e85),
                                                color = MaterialTheme.colorScheme.error,
                                                style = MaterialTheme.typography.bodySmall
                                            )
                                        }
                                        if (state.backend == Backend.HEXAGON && precision in listOf(Precision.INT8, Precision.AUTO)) Text(
                                            getString(R.string.ui_int8_encoder_feed_forward_layers_remaining_operations__8ab3a65e),
                                            style = MaterialTheme.typography.bodySmall
                                        )
                                        state.downloadMessages[model.id]?.takeIf { it.isNotBlank() }
                                            ?.let {
                                                Text(if (it == "Download cancelled") getString(R.string.ui_download_cancelled) else it, color = MaterialTheme.colorScheme.error)
                                            }
                                        if (model.id in state.downloading) {
                                            LinearProgressIndicator(progress = {
                                                state.downloading[model.id] ?: 0f
                                            }, modifier = Modifier.fillMaxWidth())
                                            TextButton(onClick = { repository.cancelDownload(model.id) }) {
                                                Text(
                                                    getString(R.string.ui_cancel_download)
                                                )
                                            }
                                        } else if (model.id in state.removing) {
                                            Text(getString(R.string.ui_removing))
                                        } else if (model.installed) {
                                            if (!model.optimized) TextButton(onClick = { requestDownload(model.id) }) { Text(getString(R.string.ui_download_fast_onnx_model)) }
                                            if (!model.fullPrecision) TextButton(onClick = { requestDownload(model.id) }) { Text(getString(R.string.ui_download_fp32_weights)) }
                                            Row {
                                                RadioButton(
                                                    selected = state.selected[language] == model.id,
                                                    onClick = { repository.select(model.id) })
                                                TextButton(onClick = { repository.select(model.id) }) {
                                                    Text(
                                                        if (state.selected[language] == model.id) getString(R.string.ui_selected) else getString(R.string.ui_use_model)
                                                    )
                                                }
                                                TextButton(
                                                    onClick = { repository.remove(model.id) },
                                                    enabled = model.id !in state.removing
                                                ) { Text(getString(R.string.ui_remove)) }
                                            }
                                        } else Button(
                                            onClick = {
                                                requestDownload(model.id)
                                            },
                                            enabled = model.id !in state.removing
                                        ) { Text(getString(R.string.ui_download)) }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private fun Precision.label(context: android.content.Context): String = when (this) {
    Precision.AUTO -> context.getString(R.string.ui_automatic)
    Precision.FLOAT32 -> context.getString(R.string.ui_fp32_full_precision)
    Precision.FLOAT16 -> context.getString(R.string.ui_fp16_unavailable_in_this_build)
    Precision.INT8 -> context.getString(R.string.ui_int8_mixed_with_fp32)
}
