package org.furrysoftwarefoundation.fumokeyboard.settings

import android.content.ComponentName
import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import org.furrysoftwarefoundation.fumokeyboard.ime.FumoInputMethodService

internal data class KeyboardSetupState(val enabled: Boolean, val selected: Boolean)

@Composable
internal fun rememberKeyboardSetupState(): KeyboardSetupState {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val component = remember(context) { ComponentName(context, FumoInputMethodService::class.java) }
    fun read(): KeyboardSetupState {
        val manager = context.getSystemService(InputMethodManager::class.java)
        val selected =
            Settings.Secure.getString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
        return KeyboardSetupState(
            manager.enabledInputMethodList.any {
                ComponentName(
                    it.packageName,
                    it.serviceName
                ) == component
            },
            selected?.let(ComponentName::unflattenFromString) == component,
        )
    }

    var state by remember { mutableStateOf(read()) }
    DisposableEffect(context, lifecycle) {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                state = read()
            }
        }
        val resume = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) state = read()
        }
        for (setting in listOf(
            Settings.Secure.DEFAULT_INPUT_METHOD,
            Settings.Secure.ENABLED_INPUT_METHODS
        )) {
            context.contentResolver.registerContentObserver(
                Settings.Secure.getUriFor(setting),
                false,
                observer
            )
        }
        lifecycle.addObserver(resume)
        state = read()
        onDispose {
            lifecycle.removeObserver(resume)
            context.contentResolver.unregisterContentObserver(observer)
        }
    }
    return state
}
