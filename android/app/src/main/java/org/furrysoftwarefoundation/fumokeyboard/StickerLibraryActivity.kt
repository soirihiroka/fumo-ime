package org.furrysoftwarefoundation.fumokeyboard

import org.furrysoftwarefoundation.fumokeyboard.R
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.core.*
import org.furrysoftwarefoundation.fumokeyboard.data.ImageLibrary
import org.furrysoftwarefoundation.fumokeyboard.settings.nativeKeyboardPalette
import uniffi.ime_render.SurfaceMode

/** Android photo-picker adapter; the library itself is painted by Rust/Skia. */
class StickerLibraryActivity : ComponentActivity() {
    private val library by lazy { ImageLibrary(this) }
    private lateinit var surface:RustKeyboardView
    private var state=KeyboardUiState(KeyboardProfile(),panel=KeyboardPanel.MEDIA)
    private var importing=false
    private val picker=registerForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(20)) {uris->
        if(uris.isNotEmpty()) {
            importing=true;state=state.copy(mediaMessage=getString(R.string.ui_importing_stickers));render()
            lifecycleScope.launch {
                val failures=withContext(Dispatchers.IO) {uris.mapNotNull {uri->runCatching {library.import(uri)}.exceptionOrNull()?.message}}
                importing=false;state=state.copy(mediaMessage=failures.firstOrNull().orEmpty());refresh()
            }
        }
    }
    override fun onCreate(savedInstanceState:Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        state=state.copy(darkTheme=resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK==android.content.res.Configuration.UI_MODE_NIGHT_YES)
        surface=RustKeyboardView(this,onAction={action->when(action) {
            KeyAction.ImportImages->if(!importing)picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
            is KeyAction.RemoveImage->lifecycleScope.launch {
                val error=withContext(Dispatchers.IO) {runCatching {library.remove(action.id)}.exceptionOrNull()}
                state=state.copy(mediaMessage=error?.message.orEmpty());refresh()
            }
            KeyAction.ShowKeys->finish()
            else->Unit
        }})
        surface.contentDescription=getString(R.string.ui_sticker_library)
        setContentView(surface);render();lifecycleScope.launch {refresh()}
    }
    private suspend fun refresh() {state=state.copy(images=withContext(Dispatchers.IO) {library.entries()});render()}
    private fun render() {surface.render(state,colors=nativeKeyboardPalette(this,state.darkTheme),surfaceMode=SurfaceMode.MEDIA_LIBRARY)}
    override fun onDestroy() {surface.close();super.onDestroy()}
    override fun finish() {
        if(intent.getBooleanExtra("from_keyboard",false))getSharedPreferences("media_ui",MODE_PRIVATE).edit().putBoolean("return_to_images",true).apply()
        super.finish()
    }
}
