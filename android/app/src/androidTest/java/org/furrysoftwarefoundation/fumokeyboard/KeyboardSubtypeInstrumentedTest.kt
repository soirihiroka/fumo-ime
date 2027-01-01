package org.furrysoftwarefoundation.fumokeyboard

import android.view.inputmethod.InputMethodManager
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class KeyboardSubtypeInstrumentedTest {
    @Test fun systemPickerTracksEnabledLanguageAndLayoutProfiles() = runBlocking {
        val context=InstrumentationRegistry.getInstrumentation().targetContext
        val preferences=KeyboardPreferences(context)
        val previous=preferences.settings.first()
        val manager=context.getSystemService(InputMethodManager::class.java)
        val method=manager.inputMethodList.single { it.packageName==context.packageName }
        val declared=(0 until method.subtypeCount).map(method::getSubtypeAt)
        assertEquals(EnabledKeyboard.available.map { it.id }.toSet(),declared.map { it.getExtraValueOf("ProfileId") }.toSet())
        try {
            for(profiles in listOf(EnabledKeyboard.defaults,EnabledKeyboard.available)) {
                preferences.update { it.copy(enabledKeyboards=profiles) }
                preferences.settings.first()
                assertEquals(profiles.map { it.id }.toSet(),manager.getEnabledInputMethodSubtypeList(method,false)
                    .map { it.getExtraValueOf("ProfileId") }.toSet())
            }
        } finally {
            preferences.update {current->previous.copy(heightRevision=current.heightRevision)}
            preferences.settings.first()
        }
    }
}
