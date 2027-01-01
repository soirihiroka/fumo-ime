package org.furrysoftwarefoundation.fumokeyboard.ime

import org.junit.Assert.*
import org.junit.Test

class KeyboardProfileSelectionTest {
    private val enabled=setOf("en_US:qwerty","ja_JP:qwerty","zh_TW:zhuyin","zh_TW:zhuyin9")

    @Test fun reselectingTheSavedProfileCannotPinOverANewerSettingsChoice() {
        val selection=KeyboardProfileSelection()
        selection.preferences("en_US:qwerty",enabled,"en_US:qwerty")
        selection.requested("en_US:qwerty")
        assertEquals("zh_TW:zhuyin",selection.preferences("zh_TW:zhuyin",enabled,null))
    }

    @Test fun frameworkAcknowledgmentIsObservableEvenAfterNativeChoiceWasSaved() {
        val selection=KeyboardProfileSelection()
        selection.preferences("en_US:qwerty",enabled,"en_US:qwerty")
        selection.requested("zh_TW:zhuyin")
        selection.preferences("zh_TW:zhuyin",enabled,null)
        assertEquals("zh_TW:zhuyin",selection.frameworkChanged("zh_TW:zhuyin",enabled))
        assertEquals("zh_TW:zhuyin",selection.frameworkProfileId)
        val cold=KeyboardProfileSelection()
        assertEquals("en_US:qwerty",cold.preferences("zh_TW:zhuyin",enabled,
            "en_US:qwerty",persistedFramework=selection.frameworkProfileId))
    }

    @Test fun explicitTraditionalSelectionSurvivesFastStartAndStaleSubtype() {
        val selection=KeyboardProfileSelection()
        assertEquals("en_US:qwerty",selection.preferences("en_US:qwerty",enabled,"en_US:qwerty"))
        selection.requested("zh_TW:zhuyin")
        // Engine startup may finish before the serialized preferences emission.
        assertEquals("zh_TW:zhuyin",selection.preferences("en_US:qwerty",enabled,"en_US:qwerty"))
        assertEquals("zh_TW:zhuyin",selection.preferences("zh_TW:zhuyin",enabled,"en_US:qwerty"))
        assertNull(selection.frameworkChanged("en_US:qwerty",enabled))
        assertEquals("zh_TW:zhuyin",selection.preferences("zh_TW:zhuyin",enabled,"en_US:qwerty"))
    }

    @Test fun actualSystemPickerChangeOverridesAndWaitsForPersistence() {
        val selection=KeyboardProfileSelection()
        selection.preferences("en_US:qwerty",enabled,"en_US:qwerty")
        selection.requested("zh_TW:zhuyin9")
        selection.preferences("zh_TW:zhuyin9",enabled,null)
        assertEquals("ja_JP:qwerty",selection.frameworkChanged("ja_JP:qwerty",enabled))
        assertEquals("ja_JP:qwerty",selection.preferences("zh_TW:zhuyin9",enabled,null))
        assertEquals("ja_JP:qwerty",selection.preferences("ja_JP:qwerty",enabled,null))
        assertNull(selection.frameworkChanged("ja_JP:qwerty",enabled))
    }

    @Test fun startupFrameworkChoiceIsUsedOnceAndExplicitNativeRequestWins() {
        val selection=KeyboardProfileSelection()
        assertNull(selection.frameworkChanged("ja_JP:qwerty",emptySet()))
        assertEquals("ja_JP:qwerty",selection.preferences("en_US:qwerty",enabled,"en_US:qwerty"))
        selection.preferences("ja_JP:qwerty",enabled,null)
        assertEquals("zh_TW:zhuyin",selection.preferences("zh_TW:zhuyin",enabled,"en_US:qwerty"))
        val earlyNative=KeyboardProfileSelection()
        earlyNative.requested("zh_TW:zhuyin")
        assertEquals("zh_TW:zhuyin",earlyNative.preferences("en_US:qwerty",enabled,"en_US:qwerty"))
    }

    @Test fun removedProfilesAndUnknownFrameworkEntriesCannotBecomeEnabled() {
        val selection=KeyboardProfileSelection()
        selection.preferences("en_US:qwerty",enabled,null)
        selection.requested("zh_TW:zhuyin")
        assertEquals("en_US:qwerty",selection.preferences("en_US:qwerty",setOf("en_US:qwerty"),null))
        assertNull(selection.frameworkChanged("unknown:layout",enabled))
    }

    @Test fun coldServiceRetainsTraditionalWhenFrameworkSubtypeHasNotChanged() {
        val selection=KeyboardProfileSelection()
        assertEquals("zh_TW:zhuyin",selection.preferences("zh_TW:zhuyin",enabled,
            "en_US:qwerty",persistedFramework="en_US:qwerty",savedHasFrameworkSubtype=false))
        assertNull(selection.frameworkChanged("en_US:qwerty",enabled))
        val changed=KeyboardProfileSelection()
        assertEquals("ja_JP:qwerty",changed.preferences("zh_TW:zhuyin",enabled,
            "ja_JP:qwerty",persistedFramework="en_US:qwerty",savedHasFrameworkSubtype=false))
    }

    @Test fun migrationKeepsNativeProfileWithoutAFrameworkSubtype() {
        val selection=KeyboardProfileSelection()
        assertEquals("zh_TW:zhuyin9",selection.preferences("zh_TW:zhuyin9",enabled,
            "en_US:qwerty",savedHasFrameworkSubtype=false))
    }
}
