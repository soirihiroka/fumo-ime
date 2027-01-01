package org.furrysoftwarefoundation.fumokeyboard.settings

import org.furrysoftwarefoundation.fumokeyboard.R
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustIme
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction

/** Settings owns file selection; the native Chinese decoder validates and stores the table. */
class ChineseCodeTableActivity : SettingsPageActivity() {
    @Composable
    override fun Page() {
        val scope=rememberCoroutineScope()
        var importing by remember {mutableStateOf(false)}
        var status by remember {mutableStateOf("")}
        var error by remember {mutableStateOf(false)}
        val picker=rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) {uri->
            if(uri!=null && !importing) {
                importing=true;status="";error=false
                scope.launch {
                    try {
                        val entries=withContext(Dispatchers.IO) {
                            val source=readTable(uri)
                            RustIme(applicationContext.createDeviceProtectedStorageContext()).use {
                                it.importChineseCodeTable("q9",source)
                            }
                        }
                        status=getString(R.string.ui_imported_1_d_q9_entries_you_can_now_enable_q9_in_keyboards, entries)
                    } catch(cancelled:CancellationException) {throw cancelled}
                    catch(failure:Exception) {error=true;status=failure.message ?: getString(R.string.ui_could_not_import_this_code_table)}
                    finally {importing=false}
                }
            }
        }
        SettingsPageScaffold(title=getString(R.string.ui_chinese_code_tables),onBack={finish()}) {
            item {
                SettingsGroup {
                    Column(Modifier.fillMaxWidth().padding(16.dp)) {
                        Text("Q9 九方",style=MaterialTheme.typography.titleMedium)
                        Text(getString(R.string.ui_the_q9_layout_requires_an_imported_compatible_code_tab_c6934f5f),
                            modifier=Modifier.padding(top=8.dp),style=MaterialTheme.typography.bodyMedium)
                        Text(getString(R.string.ui_choose_a_utf_8_tsv_file_each_line_contains_code_text_a_3b6f0d21),
                            modifier=Modifier.padding(top=8.dp),style=MaterialTheme.typography.bodyMedium)
                        Text("code<TAB>text<TAB>weight",modifier=Modifier.padding(vertical=12.dp),style=MaterialTheme.typography.bodyMedium)
                        Button(enabled=!importing,onClick={picker.launch(arrayOf("text/plain","text/tab-separated-values","application/octet-stream","*/*"))}) {
                            Text(getString(R.string.ui_choose_q9_code_table))
                        }
                        if(importing) LinearProgressIndicator(Modifier.fillMaxWidth().padding(top=12.dp))
                        if(status.isNotEmpty()) Text(status,modifier=Modifier.padding(top=12.dp),
                            color=if(error)MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
                            style=MaterialTheme.typography.bodyMedium)
                    }
                }
            }
            item {
                SettingsGroup {
                    Text(getString(R.string.ui_pinyin_nine_key_pinyin_zhuyin_nine_key_zhuyin_shuangpi_df076f28),
                        modifier=Modifier.padding(16.dp),style=MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }
    private fun readTable(uri:Uri):String {
        val maximum=64*1024*1024
        val bytes=contentResolver.openInputStream(uri)?.use {input->
            val output=ByteArrayOutputStream();val buffer=ByteArray(8192)
            while(true) {
                val count=input.read(buffer);if(count<0)break
                require(output.size()+count<=maximum) {getString(R.string.ui_q9_table_exceeds_64_mib)}
                output.write(buffer,0,count)
            }
            output.toByteArray()
        } ?: error(getString(R.string.ui_could_not_open_the_selected_file))
        require(bytes.isNotEmpty()) {getString(R.string.ui_the_selected_code_table_is_empty)}
        return Charsets.UTF_8.newDecoder().onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT).decode(ByteBuffer.wrap(bytes)).toString().removePrefix("\uFEFF")
    }
}
