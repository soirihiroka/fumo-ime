package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustIme
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard

private data class DictionaryWord(val word: String, val reading: String)

/** Shared personal vocabulary UI, with language-specific readings or shortcuts. */
@Composable
internal fun PersonalDictionaryEditor(profile: EnabledKeyboard) {
    val context = LocalContext.current
    val strings = LocalResources.current
    val engine = remember { RustIme(context.applicationContext) }
    DisposableEffect(engine) { onDispose { engine.close() } }
    val scope = rememberCoroutineScope()
    val latin = profile.language == InputLanguage.LATIN
    var word by rememberSaveable(profile.locale) { mutableStateOf("") }
    var reading by rememberSaveable(profile.locale) { mutableStateOf("") }
    var entries by remember { mutableStateOf<List<DictionaryWord>>(emptyList()) }
    var message by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(true) }
    var confirmClear by rememberSaveable { mutableStateOf(false) }
    suspend fun refresh() {
        entries = withContext(Dispatchers.IO) {
            if (latin) engine.latinWords(profile.locale)
                .map { DictionaryWord(it.word, it.shortcut.orEmpty()) }
            else engine.cjkWords(profile.language, profile.locale).filterNot { it.learned }
                .map { DictionaryWord(it.text, it.reading) }
        }
    }

    fun perform(success: String, onSuccess: () -> Unit = {}, operation: () -> Unit) {
        busy = true
        scope.launch {
            try {
                withContext(Dispatchers.IO) { operation() }
                refresh()
                onSuccess()
                message = success
            } catch (error: Exception) {
                if (error is kotlinx.coroutines.CancellationException) throw error
                message = strings.getString(R.string.ui_couldn_t_update_the_dictionary_please_try_again)
            } finally {
                busy = false
            }
        }
    }
    LaunchedEffect(profile.locale) {
        try {
            refresh()
        } catch (error: Exception) {
            if (error is kotlinx.coroutines.CancellationException) throw error
            message = strings.getString(R.string.ui_couldn_t_load_the_dictionary_reopen_this_page_to_retry)
        } finally {
            busy = false
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
        Text(
            when (profile.language) {
                InputLanguage.LATIN -> strings.getString(R.string.ui_add_a_word_with_an_optional_shortcut)
                InputLanguage.JAPANESE -> strings.getString(R.string.ui_add_a_word_and_its_kana_reading)
                InputLanguage.CHINESE -> strings.getString(R.string.ui_add_a_word_and_its_pinyin_reading_using_lowercase_lett_607816fa)
                InputLanguage.KOREAN -> strings.getString(R.string.ui_add_a_word_and_its_hangul_or_dubeolsik_reading)
            }
        )
        Card {
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                DictionaryTextField(word, { word = it }, strings.getString(R.string.ui_word), Modifier.fillMaxWidth())
                DictionaryTextField(
                    reading, { reading = it }, when (profile.language) {
                        InputLanguage.LATIN -> strings.getString(R.string.ui_shortcut_optional)
                        InputLanguage.JAPANESE -> strings.getString(R.string.ui_kana_reading)
                        InputLanguage.CHINESE -> strings.getString(R.string.ui_pinyin_reading)
                        InputLanguage.KOREAN -> strings.getString(R.string.ui_hangul_or_dubeolsik_reading)
                    }, Modifier.fillMaxWidth()
                )
                Button(
                    enabled = !busy && word.isNotBlank() && (latin || reading.isNotBlank()),
                    onClick = {
                        val savedWord = word.trim()
                        val savedReading = reading.trim()
                        perform(strings.getString(R.string.ui_word_saved), onSuccess = { word = ""; reading = "" }) {
                            if (latin) engine.addLatinWord(
                                profile.locale, savedWord, savedReading.ifEmpty { null })
                            else engine.addCjkWord(
                                profile.language, profile.locale, savedReading, savedWord
                            )
                        }
                    }) { Text(strings.getString(R.string.ui_save_word)) }
            }
        }
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodyMedium)
        Text(strings.getString(R.string.ui_saved_words), style = MaterialTheme.typography.titleMedium)
        if (!busy && entries.isEmpty()) Text(
            strings.getString(R.string.ui_no_personal_words_yet), color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        SettingsGroup {
            entries.forEach { entry ->
                Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .padding(16.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(entry.word, style = MaterialTheme.typography.bodyLarge)
                            if (entry.reading.isNotEmpty()) Text(
                                entry.reading, color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        TextButton(enabled = !busy, onClick = {
                            perform(strings.getString(R.string.ui_word_deleted)) {
                                if (latin) engine.removeLatinWord(profile.locale, entry.word)
                                else engine.removeCjkWord(
                                    profile.language, profile.locale, entry.reading, entry.word
                                )
                            }
                        }) { Text(strings.getString(R.string.ui_delete)) }
                    }
                }
            }
        }
        Card {
            Column(Modifier.padding(16.dp)) {
                Text(strings.getString(R.string.ui_learned_words), style = MaterialTheme.typography.titleMedium)
                Text(strings.getString(R.string.ui_clear_personalized_typing_history_for_1_s_your_saved_w_ed57ccda, profile.name))
                TextButton(
                    enabled = !busy,
                    onClick = { confirmClear = true }) { Text(strings.getString(R.string.ui_clear_learned_history)) }
            }
        }
    }
    if (confirmClear) AlertDialog(
        onDismissRequest = { confirmClear = false },
        title = { Text(strings.getString(R.string.ui_clear_learned_history_1d06b149)) },
        text = { Text(strings.getString(R.string.ui_this_removes_learned_words_for_1_s_your_saved_words_are_kept, profile.name)) },
        confirmButton = {
            TextButton(onClick = {
                confirmClear = false
                perform(strings.getString(R.string.ui_personalized_history_cleared)) {
                    engine.clearLearning(
                        profile.language, profile.locale
                    )
                }
            }) { Text(strings.getString(R.string.ui_clear)) }
        },
        dismissButton = { TextButton(onClick = { confirmClear = false }) { Text(strings.getString(R.string.ui_cancel)) } },
    )
}
