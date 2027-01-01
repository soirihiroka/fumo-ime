package org.furrysoftwarefoundation.fumokeyboard.settings

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.core.*
import uniffi.ime_render.Palette
import uniffi.ime_render.SurfaceMode

fun ColorScheme.nativeKeyboardPalette()=Palette(surfaceContainer.toArgb().toUInt(),
    (if(surface.luminance()<.5f) surfaceContainerHigh else surfaceContainerLowest).toArgb().toUInt(),
    secondaryContainer.toArgb().toUInt(),onSurface.toArgb().toUInt(),onSecondaryContainer.toArgb().toUInt(),
    primary.toArgb().toUInt(),onPrimary.toArgb().toUInt(),primaryContainer.toArgb().toUInt(),onPrimaryContainer.toArgb().toUInt(),
    secondary.toArgb().toUInt(),outline.toArgb().toUInt(),onSurfaceVariant.toArgb().toUInt(),error.toArgb().toUInt())
fun nativeKeyboardPalette(context:android.content.Context,dark:Boolean)=
    (if(dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)).nativeKeyboardPalette()

@Composable
fun RustLayoutPreview(profile:KeyboardProfile,modifier:Modifier=Modifier) {
    val colors=MaterialTheme.colorScheme.nativeKeyboardPalette()
    val context=LocalContext.current
    val configuration=LocalConfiguration.current
    val preferences=remember {org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences(context.applicationContext)}
    val settings by preferences.settings.collectAsState(initial=org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings())
    var nativeHeight by remember {mutableIntStateOf(0)}
    val density=LocalDensity.current
    val sizing=if(nativeHeight>0)Modifier.height(with(density){nativeHeight.toDp()})else Modifier.wrapContentHeight()
    AndroidView(factory={RustKeyboardView(it,onDesiredHeightChanged={height->nativeHeight=height}).apply {
        importantForAccessibility=android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        clipToOutline=true
        outlineProvider=object:android.view.ViewOutlineProvider() {
            override fun getOutline(view:android.view.View,outline:android.graphics.Outline) {
                outline.setRoundRect(0,0,view.width,view.height,12*view.resources.displayMetrics.density)
            }
        }
    }},modifier=modifier.fillMaxWidth().then(sizing),
        onRelease={it.close()},update={it.render(KeyboardUiState(profile,keyPreview=false,keyEffectStyle=KeyEffectStyle.NONE,swipeTyping=false,
            keyboardKeys=settings.keyboardKeys,
            tabletLayoutMode=settings.tabletLayoutMode,
            oneHandedMode=settings.oneHandedMode,
            split=settings.splitLandscape&&configuration.orientation==android.content.res.Configuration.ORIENTATION_LANDSCAPE),
            colors=colors,surfaceMode=SurfaceMode.LAYOUT_PREVIEW)})
}
@Composable
fun RustEffectPreview(profile:KeyboardProfile,effect:KeyEffectStyle,previews:Boolean) {
    val colors=MaterialTheme.colorScheme.nativeKeyboardPalette()
    var nativeHeight by remember {mutableIntStateOf(0)}
    val density=LocalDensity.current
    val sizing=if(nativeHeight>0)Modifier.height(with(density){nativeHeight.toDp()})else Modifier.wrapContentHeight()
    AndroidView(factory={RustKeyboardView(it,onDesiredHeightChanged={height->nativeHeight=height})},
        modifier=Modifier.fillMaxWidth().then(sizing),onRelease={it.close()},
        update={it.render(KeyboardUiState(profile,keyEffectStyle=effect,keyPreview=previews,swipeTyping=false),
            colors=colors,surfaceMode=SurfaceMode.EFFECT_PREVIEW)})
}
@Composable
fun RustTrailPreview(color:SwipeTrailColor,thickness:Float,taper:Float,head:Boolean,glow:Boolean) {
    val colors=MaterialTheme.colorScheme.nativeKeyboardPalette()
    AndroidView(factory={RustKeyboardView(it)},modifier=Modifier.fillMaxWidth().height(128.dp),onRelease={it.close()},
        update={it.render(KeyboardUiState(KeyboardProfile(),swipeTrailColor=color,swipeTrailThickness=thickness,
            swipeTrailTaper=taper,swipeTrailHead=head,swipeTrailGlow=glow),colors=colors,surfaceMode=SurfaceMode.TRAIL_PREVIEW)})
}
