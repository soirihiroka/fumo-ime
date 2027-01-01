package org.furrysoftwarefoundation.fumokeyboard.data

import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.junit.Assert.*
import org.junit.Test

class KeyboardSettingsTest {
    @Test fun oneHandedModeDefaultsOffAndRetainsExplicitSide() {
        val modes=org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.entries
        for(mode in modes) assertEquals(mode,org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.fromStoredValue(mode.name))
        for(value in listOf(null,"","unknown")) assertEquals(org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.OFF,
            org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.fromStoredValue(value))
        assertEquals(org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.OFF,KeyboardSettings().oneHandedMode)
        val settings=KeyboardSettings(oneHandedMode=org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.LEFT,splitLandscape=true)
        assertEquals(settings.oneHandedMode,settings.copy(heightScale=1.2f).oneHandedMode)
        assertTrue(settings.splitLandscape)
    }
    @Test fun tabletModeStoragePreservesExistingChoicesAndDefaultsUnknownValues() {
        val modes=org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.entries
        for(mode in modes) assertEquals(mode,org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.fromStoredValue(mode.name))
        for(stored in listOf(null,"","unknown")) assertEquals(org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.AUTO,
            org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.fromStoredValue(stored))
        val full=KeyboardSettings(tabletLayoutMode=org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.FULL_WIDTH,splitLandscape=true)
        assertTrue(full.copy(darkTheme=true).splitLandscape)
        assertEquals(full.tabletLayoutMode,full.copy(heightScale=1.2f).tabletLayoutMode)
    }
    @Test fun koreanProfileIsIndependentDiscoverableAndRetained() {
        val ko=EnabledKeyboard.available.single {it.id=="ko_KR:dubeolsik"}
        assertEquals(InputLanguage.KOREAN,ko.language)
        assertTrue(EnabledKeyboard.languagesMatching("Korean").contains(ko))
        assertTrue(EnabledKeyboard.languagesMatching("한국어").contains(ko))
        assertEquals(listOf(ko),EnabledKeyboard.decode(ko.id))
        assertEquals("dubeolsik",KeyboardSettings(enabledKeyboards=listOf(ko),activeKeyboardId=ko.id).currentKeyboard.layout)
    }

    @Test fun traditionalZhuyinIsDiscoverableByEnglishNativeNameAndInputMethod() {
        for(query in listOf("Traditional Chinese Taiwan","注音","bopomofo","繁體 臺灣")) {
            assertTrue(query,EnabledKeyboard.languagesMatching(query).any { it.locale=="zh_TW" })
        }
        assertEquals("zhuyin",EnabledKeyboard.available.first { it.locale=="zh_TW" }.layout)
        for(layout in listOf("zhuyin","zhuyin9")) {
            val profile=EnabledKeyboard.available.single { it.id=="zh_TW:$layout" }
            assertEquals(InputLanguage.CHINESE,profile.language)
            assertTrue(profile.setupDescription!!.contains("Traditional Chinese"))
            assertEquals(listOf(profile),EnabledKeyboard.decode(profile.id))
        }
        assertTrue(EnabledKeyboard.languagesMatching("Simplified Chinese").all { it.locale=="zh_CN" })
        assertTrue(EnabledKeyboard.languagesMatching("no-such-language").isEmpty())
    }
    @Test fun defaultsUseEnglishQwertyAndIncludeJapaneseQwerty() {
        val settings=KeyboardSettings()
        assertEquals(EnabledKeyboard("en_US","qwerty"),settings.currentKeyboard)
        assertEquals(org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.AUTO,settings.tabletLayoutMode)
        assertEquals(listOf("en_US:qwerty","ja_JP:qwerty"),settings.enabledKeyboards.map { it.id })
        assertEquals(settings.enabledKeyboards,EnabledKeyboard.decode(null))
        assertEquals(settings.enabledKeyboards,EnabledKeyboard.decode("unsupported;ja_JP:kana"))
    }

    @Test fun addingDvorakDoesNotSelectItAndExplicitChoiceIsRetained() {
        val dvorak=EnabledKeyboard("en_US","dvorak")
        val settings=KeyboardSettings(enabledKeyboards=EnabledKeyboard.defaults+dvorak)
        assertEquals("qwerty",settings.currentKeyboard.layout)
        val selected=settings.selecting(dvorak)
        assertEquals(dvorak,selected.currentKeyboard)
        assertEquals(dvorak,selected.copy(darkTheme=true,heightScale=1.2f).currentKeyboard)
        assertEquals(selected.enabledKeyboards,EnabledKeyboard.decode(selected.enabledKeyboards.joinToString(";") { it.id }))
    }

    @Test fun profileSelectionIsTheOnlyLanguageAndLayoutAuthority() {
        val settings=KeyboardSettings(enabledKeyboards=EnabledKeyboard.available)
        var current=settings
        for(profile in listOf(EnabledKeyboard("ja_JP","qwerty"),EnabledKeyboard("en_US","qwerty"),EnabledKeyboard("ja_JP","gojuon"),EnabledKeyboard("en_US","dvorak"))) {
            current=current.selecting(profile)
            assertEquals(profile.id,current.activeKeyboardId)
            assertEquals(profile,current.currentKeyboard)
        }
        assertEquals(InputLanguage.LATIN,current.currentKeyboard.language)
        assertEquals("en_US",current.latinDictionaryLocale)
    }

    @Test fun staleSelectionCannotEnableADeletedProfile() {
        val dvorak=EnabledKeyboard("en_US","dvorak")
        val settings=KeyboardSettings()
        assertEquals(settings,settings.selecting(dvorak))
        assertEquals(settings.currentKeyboard,settings.copy(activeKeyboardId=dvorak.id).currentKeyboard)
        assertEquals(EnabledKeyboard.defaults,EnabledKeyboard.decode("en_US:qwerty;en_US:qwerty;ja_JP:qwerty;invalid"))
    }
}
