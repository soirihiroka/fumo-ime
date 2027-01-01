package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.composables.icons.materialsymbols.MaterialSymbols
import com.composables.icons.materialsymbols.rounded.Arrow_forward
import com.composables.icons.materialsymbols.rounded.Check
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardProfile
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings
import org.furrysoftwarefoundation.fumokeyboard.bridge.LanguageData
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.CancellationException

@Composable
internal fun EnabledKeyboardsEditor(
    settings: KeyboardSettings,
    save: ((KeyboardSettings) -> KeyboardSettings) -> Unit,
    onAdd: () -> Unit,
    onEdit: (EnabledKeyboard) -> Unit,
) {
    val strings = LocalResources.current
    settings.enabledKeyboards.forEach { profile ->
        Card(
            onClick = { onEdit(profile) },
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 4.dp)
        ) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(12.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(Modifier.weight(1f)) {
                    Text(profile.name, style = MaterialTheme.typography.titleMedium)
                    Text(profile.layoutName, style = MaterialTheme.typography.bodyMedium)
                }
                TextButton(
                    enabled = settings.enabledKeyboards.size > 1,
                    onClick = {
                        save { old ->
                            val remaining = old.enabledKeyboards.filterNot { it.id == profile.id }
                            if (remaining.isEmpty()) return@save old
                            old.copy(enabledKeyboards = remaining)
                                .let { if (it.activeKeyboardId == profile.id) it.selecting(remaining.first()) else it }
                        }
                    }) { Text(strings.getString(R.string.ui_remove)) }
            }
        }
    }
    Button(onClick = onAdd) { Text(strings.getString(R.string.ui_add_keyboard)) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun KeyboardSetupScreen(
    initial: EnabledKeyboard?,
    enabled: List<EnabledKeyboard>,
    locale: String?,
    onSelectLocale: (String) -> Unit,
    onBack: () -> Unit,
    onDone: (EnabledKeyboard) -> Unit,
) {
    val strings = LocalResources.current
    val configuration = LocalConfiguration.current
    val context = LocalContext.current
    val downloadScope = rememberCoroutineScope()
    val downloadStates by LanguageData.states.collectAsState()
    var installing by remember { mutableStateOf(false) }
    var installationError by remember { mutableStateOf<String?>(null) }
    var selectedLocale by rememberSaveable(locale) { mutableStateOf(locale) }
    var languageQuery by rememberSaveable { mutableStateOf("") }
    var selectedLayout by rememberSaveable(selectedLocale) {
        mutableStateOf(initial?.takeIf { it.locale == selectedLocale }?.layout ?: EnabledKeyboard.available.firstOrNull {
            it.locale == selectedLocale && it !in enabled
        }?.layout ?: "qwerty")
    }
    val displayedOptions = EnabledKeyboard.available.filter { it.locale == selectedLocale }
    val displayedSelection =
        displayedOptions.find { it.layout == selectedLayout } ?: displayedOptions.firstOrNull()
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(displayedSelection?.name ?: strings.getString(R.string.ui_add_keyboard)) },
                navigationIcon = {
                    SettingsBackButton(onClick = onBack)
                },
            )
        },
        bottomBar = {
            if (displayedSelection != null) Surface(tonalElevation = 2.dp) {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .navigationBarsPadding()
                        .padding(20.dp),
                    horizontalArrangement = Arrangement.End,
                ) {
                    TextButton(onClick = onBack) { Text(strings.getString(R.string.ui_cancel)) }
                    Button(
                        onClick = {
                            installing = true
                            installationError = null
                            downloadScope.launch {
                                try {
                                    val owner = currentCoroutineContext()
                                    withContext(Dispatchers.IO) {
                                        LanguageData.ensure(context, displayedSelection.locale) { owner.ensureActive() }
                                    }
                                    onDone(displayedSelection)
                                } catch (cancelled: CancellationException) { throw cancelled }
                                catch (error: Exception) { installationError = error.message }
                                finally { installing = false }
                            }
                        },
                        enabled = !installing && (initial != null || displayedSelection !in enabled),
                        modifier = Modifier.padding(start = 12.dp)
                    ) { Text(strings.getString(R.string.ui_done)) }
                }
            }
        },
    ) { padding ->
        LazyColumn(
            Modifier
                .fillMaxSize()
                .padding(padding)
                .consumeWindowInsets(padding),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (displayedSelection == null) {
                item { Text(strings.getString(R.string.ui_choose_a_language), style = MaterialTheme.typography.titleMedium) }
                item {
                    OutlinedTextField(value=languageQuery,onValueChange={languageQuery=it},
                        modifier=Modifier.fillMaxWidth(),singleLine=true,
                        label={Text(strings.getString(R.string.ui_search_languages_or_input_methods))},
                        placeholder={Text(strings.getString(R.string.ui_traditional_chinese_espa_ol))})
                }
                items(
                    EnabledKeyboard.languagesMatching(languageQuery, configuration.locales[0]),
                    key = { it.locale }) { profile ->
                    Card(onClick = {
                        onSelectLocale(profile.locale)
                    }, modifier = Modifier.fillMaxWidth()) {
                        ListItem(
                            supportingContent = {
                                Text(EnabledKeyboard.available.filter { it.locale == profile.locale }
                                    .joinToString(" · ") { it.layoutName })
                            },
                            trailingContent = { Icon(MaterialSymbols.Rounded.Arrow_forward, null) },
                            colors = androidx.compose.material3.ListItemDefaults.colors(
                                containerColor = MaterialTheme.colorScheme.surfaceContainer
                            ),
                            modifier = Modifier.heightIn(min = 80.dp),
                        ) { Text(profile.name) }
                    }
                }
            } else {
                item {
                    val bytes = remember(displayedSelection.locale) { LanguageData.downloadBytes(context, displayedSelection.locale) }
                    if (bytes > 0) Text(strings.getString(R.string.language_data_download_size,
                        android.text.format.Formatter.formatShortFileSize(context, bytes)),
                        style = MaterialTheme.typography.bodyMedium)
                    val download = downloadStates[LanguageData.id(displayedSelection.locale)]
                    if (bytes > 0 && installing && download != null && !download.ready) {
                        Text(strings.getString(R.string.language_data_downloading, displayedSelection.name,
                            (download.received * 100 / download.total.coerceAtLeast(1)).toInt()))
                    }
                    installationError?.let { Text(strings.getString(R.string.ui_download_failed_1_s, it),
                        color = MaterialTheme.colorScheme.error) }
                }
                if (displayedSelection.language == org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage.CHINESE) item {
                    Text(strings.getString(R.string.ui_chinese_writing_system),style=MaterialTheme.typography.titleMedium)
                    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(8.dp)) {
                        for ((id,label) in listOf("zh_CN" to "简体", "zh_TW" to "繁體・臺灣", "zh_HK" to "繁體・香港")) {
                            FilterChip(selected=selectedLocale==id,onClick={selectedLocale=id},enabled=!installing,
                                label={Text(label)},modifier=Modifier.weight(1f))
                        }
                    }
                    Text(when(selectedLocale) {
                        "zh_TW" -> strings.getString(R.string.ui_traditional_chinese_taiwan_zhuyin)
                        "zh_HK" -> strings.getString(R.string.ui_traditional_chinese_hong_kong)
                        else -> strings.getString(R.string.ui_simplified_chinese_switch_to_for_zhuyin)
                    },style=MaterialTheme.typography.bodyMedium)
                }
                item {
                    Text(strings.getString(R.string.ui_keyboard_layout), style = MaterialTheme.typography.titleMedium)
                }
                item {
                    KeyboardLayoutCarousel(
                        profiles = displayedOptions,
                        selected = displayedSelection,
                        onSelect = { if (!installing) selectedLayout = it.layout },
                    )
                }
                item {
                    Column(
                        Modifier.fillMaxWidth().padding(top = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(displayedSelection.layoutName, style = MaterialTheme.typography.titleMedium)
                        displayedSelection.setupDescription?.let {
                            val description = when (displayedSelection.layout) {
                                "q9" -> strings.getString(R.string.ui_requires_an_imported_q9_code_table)
                                "zhuyin" -> strings.getString(R.string.ui_traditional_chinese_standard_37_symbol_zhuyin_with_tone_keys)
                                "zhuyin9" -> strings.getString(R.string.ui_traditional_chinese_nine_key_zhuyin)
                                else -> it
                            }
                            Text(description, style = MaterialTheme.typography.bodyMedium)
                        }
                        if (displayedSelection in enabled) Text(
                            strings.getString(R.string.ui_already_added),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (displayedSelection.layout == "q9") {
                            val context = LocalContext.current
                            TextButton(onClick = {
                                context.startActivity(android.content.Intent(context, ChineseCodeTableActivity::class.java))
                            }) { Text(strings.getString(R.string.ui_import_q9_code_table)) }
                        }
                    }
                }
            }
        }
    }
}

/** Real Rust thumbnails stay compact; one radio choice owns preview and pill. */
@Composable
private fun KeyboardLayoutCarousel(
    profiles: List<EnabledKeyboard>,
    selected: EnabledKeyboard,
    onSelect: (EnabledKeyboard) -> Unit,
) {
    val strings = LocalResources.current
    val state = rememberLazyListState()
    LaunchedEffect(selected.id, profiles.map { it.id }) {
        val index = profiles.indexOfFirst { it.id == selected.id }
        if (index >= 0) {
            val visible = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
            if (visible == null || visible.offset < state.layoutInfo.viewportStartOffset ||
                visible.offset + visible.size > state.layoutInfo.viewportEndOffset
            ) state.animateScrollToItem(index)
        }
    }
    LazyRow(
        state = state,
        modifier = Modifier.requiredWidth(LocalConfiguration.current.screenWidthDp.dp).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(0.dp),
        verticalAlignment = Alignment.Bottom,
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
    ) {
        items(profiles, key = { it.id }) { profile ->
            val checked = profile.id == selected.id
            val container by animateColorAsState(
                if (checked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surface,
                label = "Layout selection color",
            )
            val foreground = if (checked) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface
            Column(
                Modifier.width(170.dp).padding(horizontal = 4.dp)
                    .testTag("layout-choice-${profile.id}")
                    .selectable(selected = checked, role = Role.RadioButton, onClick = { onSelect(profile) })
                    .clearAndSetSemantics {
                        text = AnnotatedString(profile.layoutName)
                        this.selected = checked
                        role = Role.RadioButton
                        onClick(label = strings.getString(R.string.ui_select_layout)) { onSelect(profile); true }
                    },
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Surface(
                    modifier = Modifier.fillMaxWidth().clearAndSetSemantics { },
                    shape = RoundedCornerShape(12.dp),
                    color = MaterialTheme.colorScheme.surfaceContainer,
                ) { KeyboardLayoutPreview(profile) }
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = CircleShape,
                    color = container,
                    border = if (checked) null else BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
                ) {
                    Row(
                        Modifier.heightIn(min = 32.dp).padding(horizontal = 8.dp, vertical = 4.dp),
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (checked) Icon(MaterialSymbols.Rounded.Check, null, Modifier.size(20.dp), tint = foreground)
                        else Box(Modifier.size(20.dp).border(1.5.dp, MaterialTheme.colorScheme.outline, CircleShape))
                        Text(
                            layoutChoiceTitle(profile),
                            style = MaterialTheme.typography.titleSmall,
                            color = foreground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

private fun layoutChoiceTitle(profile: EnabledKeyboard): String = when (profile.layout) {
    "dubeolsik" -> "두벌식"
    "kana12" -> "12キー"
    "qwerty" -> if (profile.language == org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage.CHINESE) "拼音 QWERTY" else "QWERTY"
    "godan" -> "Godan"
    else -> profile.layoutName
}

@Composable
private fun KeyboardLayoutPreview(profile: EnabledKeyboard) {
    val layout = remember(profile) { KeyboardProfile.alphabet(profile.locale, profile.layout) }
    RustLayoutPreview(layout, Modifier.fillMaxWidth())
}
