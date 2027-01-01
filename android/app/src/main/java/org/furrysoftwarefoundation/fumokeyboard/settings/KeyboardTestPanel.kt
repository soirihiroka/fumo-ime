package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.compose.ui.platform.LocalResources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import com.composables.icons.materialsymbols.MaterialSymbols
import com.composables.icons.materialsymbols.rounded.Expand_more
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private enum class TestFieldType(val label: Int, val keyboardType: KeyboardType) {
    TEXT(R.string.ui_plain_text, KeyboardType.Text),
    MULTILINE(R.string.ui_multiline, KeyboardType.Text),
    EMAIL(R.string.ui_email, KeyboardType.Email),
    URL(R.string.ui_url, KeyboardType.Uri),
    PHONE(R.string.ui_phone, KeyboardType.Phone),
    NUMBER(R.string.ui_number, KeyboardType.Number),
    DECIMAL(R.string.ui_decimal, KeyboardType.Decimal),
    PASSWORD(R.string.ui_password, KeyboardType.Password),
    PIN(R.string.ui_number_password, KeyboardType.NumberPassword);

    val isPassword get() = this == PASSWORD || this == PIN
}

@Composable
internal fun KeyboardTestPanel() {
    val strings = LocalResources.current
    var type by rememberSaveable { mutableStateOf(TestFieldType.TEXT) }
    val actions = listOf(
        R.string.ui_done to ImeAction.Done, R.string.ui_search to ImeAction.Search,
        R.string.ui_send to ImeAction.Send, R.string.ui_go to ImeAction.Go, R.string.ui_next to ImeAction.Next
    )
    var actionName by rememberSaveable { mutableIntStateOf(R.string.ui_done) }
    val action =
        if (type == TestFieldType.MULTILINE) ImeAction.Default else actions.first { it.first == actionName }.second
    // Test input stays in memory, and changing the field type starts a fresh editor.
    var value by remember(type) { mutableStateOf(TextFieldValue()) }
    var lastAction by remember { mutableStateOf<Int?>(null) }
    var focusRequest by remember { mutableIntStateOf(0) }
    val focus = remember { FocusRequester() }
    val bringIntoView = remember { BringIntoViewRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(focusRequest) {
        if (focusRequest > 0) {
            focus.requestFocus()
            keyboard?.show()
        }
    }
    Card(
        shape = RoundedCornerShape(28.dp), colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainer
        )
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Text(strings.getString(R.string.ui_keyboard_test), style = MaterialTheme.typography.titleMedium)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                TestOptionMenu(
                    strings.getString(R.string.ui_field_type),
                    type,
                    TestFieldType.entries,
                    Modifier.weight(1f),
                    display = { strings.getString(it.label) },
                ) { selected ->
                    type = selected
                    lastAction = null
                    focusRequest++
                }
                if (type != TestFieldType.MULTILINE) {
                    TestOptionMenu(
                        strings.getString(R.string.ui_enter_key),
                        actionName,
                        actions.map { it.first },
                        Modifier.weight(1f),
                        display = { strings.getString(it) },
                    ) {
                        actionName = it
                        lastAction = null
                        focusRequest++
                    }
                }
            }
            // Recreate the editor so input connections and password semantics match the preset.
            key(type) {
                OutlinedTextField(
                    value = value, onValueChange = { value = it },
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("keyboard-test-input")
                        .focusRequester(focus)
                        .bringIntoViewRequester(bringIntoView)
                        .onFocusChanged { state ->
                            if (state.isFocused) scope.launch {
                                bringIntoView.bringIntoView()
                                delay(300)
                                bringIntoView.bringIntoView()
                            }
                        },
                    label = { Text(strings.getString(R.string.ui_try_typing)) },
                    singleLine = type != TestFieldType.MULTILINE,
                    minLines = if (type == TestFieldType.MULTILINE) 3 else 1,
                    maxLines = if (type == TestFieldType.MULTILINE) 5 else 1,
                    visualTransformation = if (type.isPassword) PasswordVisualTransformation() else VisualTransformation.None,
                    keyboardOptions = KeyboardOptions(
                        keyboardType = type.keyboardType, imeAction = action,
                        capitalization = if (type == TestFieldType.TEXT || type == TestFieldType.MULTILINE)
                            KeyboardCapitalization.Sentences else KeyboardCapitalization.None,
                        autoCorrectEnabled = type == TestFieldType.TEXT || type == TestFieldType.MULTILINE,
                    ),
                    keyboardActions = KeyboardActions(onAny = { lastAction = actionName }),
                )
            }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    lastAction?.let { strings.getString(R.string.ui_last_action_1_s, strings.getString(it)) }.orEmpty(),
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                TextButton(enabled = value.text.isNotEmpty(), onClick = {
                    value = TextFieldValue()
                    lastAction = null
                    focusRequest++
                }) { Text(strings.getString(R.string.ui_clear)) }
            }
        }
    }
}

@Composable
private fun <T> TestOptionMenu(
    label: String,
    selected: T,
    options: List<T>,
    modifier: Modifier,
    display: (T) -> String,
    onSelect: (T) -> Unit
) {
    var expanded by remember { mutableStateOf(false) }
    Column(modifier) {
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Box {
            OutlinedButton(onClick = { expanded = true }, modifier = Modifier.fillMaxWidth()) {
                Text(display(selected), Modifier.weight(1f))
                Icon(MaterialSymbols.Rounded.Expand_more, null)
            }
            DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                options.forEach { option ->
                    DropdownMenuItem(text = { Text(display(option)) }, onClick = {
                        expanded = false
                        onSelect(option)
                    })
                }
            }
        }
    }
}
