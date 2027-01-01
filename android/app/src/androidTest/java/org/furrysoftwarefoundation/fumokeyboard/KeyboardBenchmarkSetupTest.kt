package org.furrysoftwarefoundation.fumokeyboard

import android.os.ParcelFileDescriptor
import android.view.inputmethod.InputMethodManager
import java.util.Locale
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.junit.Test

/** External-driver setup only. Back up/restore the preference file via adb. */
class KeyboardBenchmarkSetupTest {
    @Test fun configureExternalDriver(): Unit = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val args = InstrumentationRegistry.getArguments()
        org.junit.Assume.assumeTrue("External benchmark setup requires preference backup",
            args.getString("configureExternalBenchmark") == "true")
        val preferences = KeyboardPreferences(context)
        preferences.settings.first()
        val requested = Locale.forLanguageTag(args.getString("locale", "en-US").replace('_', '-'))
        val selected = EnabledKeyboard.available.firstOrNull {Locale.forLanguageTag(it.locale.replace('_', '-')) == requested}
            ?: error("No catalog profile for benchmark locale: $requested")
        require(args.getString("startupBenchmark") == "true" || (selected.layout in setOf("qwerty", "azerty", "qwertz", "dvorak") && requested.language !in setOf("ru", "el", "sr", "ja", "zh", "ko"))) {
            "Benchmark locale must support this driver's literal Latin-output assertions: ${selected.id}"
        }
        require(args.getString("swipeWord", "keyboard").matches(Regex("[a-z]{2,48}"))) {"Invalid ASCII swipe word"}
        val full = args.getString("features", "DETERMINISTIC") == "FULL"
        preferences.update { it.copy(enabledKeyboards = (EnabledKeyboard.defaults + selected).distinct(),
            suggestions = true, autoCorrection = full, personalization = full,
            swipeTyping = true, vibration = true, sound = full,
            keyEffectStyle = KeyEffectStyle.valueOf(args.getString("effect", "BOUNCE")),
            keyPreview = args.getString("preview", "true").toBoolean(),
            swipeTrailGlow = true, swipeTrailHead = true, swipeTrailThickness = 4f,
        ).selecting(selected) }
        val method = context.getSystemService(InputMethodManager::class.java).inputMethodList.single {it.packageName == context.packageName}
        val subtype = (0 until method.subtypeCount).map(method::getSubtypeAt).single {it.getExtraValueOf("ProfileId") == selected.id}
        // Select the matching declared framework identity as well as the saved
        // native profile. The benchmark script backs this setting up and restores it.
        ParcelFileDescriptor.AutoCloseInputStream(InstrumentationRegistry.getInstrumentation().uiAutomation
            .executeShellCommand("settings put secure selected_input_method_subtype ${subtype.hashCode()}"))
            .bufferedReader().use {it.readText()}
        val effective = preferences.settings.first()
        android.util.Log.i("FumoBenchmarkSetup", "locale=${requested.toLanguageTag()} profile=${selected.id} subtype=${subtype.hashCode()} " +
            "sound=${effective.sound} vibration=${effective.vibration} suggestions=${effective.suggestions} " +
            "autoCorrection=${effective.autoCorrection} personalization=${effective.personalization} keyPreview=${effective.keyPreview}")
    }
}
