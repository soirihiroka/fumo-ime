package org.furrysoftwarefoundation.fumokeyboard.ui.theme

import android.graphics.drawable.ColorDrawable
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalConfiguration
import androidx.core.view.WindowCompat
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun FumoKeyboardTheme(
    darkTheme: Boolean? = null,
    content: @Composable () -> Unit
) {
    val context = LocalContext.current
    val activity = LocalActivity.current
    val dark = darkTheme ?: run {
        val preferences = remember(context) { KeyboardPreferences(context) }
        val settings by preferences.settings.collectAsState(initial = KeyboardSettings())
        if (settings.followSystemTheme) isSystemInDarkTheme() else settings.darkTheme
    }
    val configuration = LocalConfiguration.current
    val colorScheme = remember(context, dark, configuration) {
        if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
    }
    val motionScheme = remember { MotionScheme.expressive() }
    // An app override can differ from Android's system theme. Match the bars to
    // the displayed activity; an IME context must not change its host app's bars.
    SideEffect {
        activity?.window?.let { window ->
            val background = colorScheme.background.toArgb()
            window.setBackgroundDrawable(ColorDrawable(background))
            WindowCompat.getInsetsController(window, window.decorView).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
    }

    MaterialExpressiveTheme(
        motionScheme = motionScheme,
        colorScheme = colorScheme,
        content = content
    )
}
