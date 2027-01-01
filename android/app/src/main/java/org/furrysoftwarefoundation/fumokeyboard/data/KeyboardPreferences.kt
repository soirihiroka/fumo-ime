package org.furrysoftwarefoundation.fumokeyboard.data

import android.content.Context
import android.view.inputmethod.InputMethodManager
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.floatPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import org.furrysoftwarefoundation.fumokeyboard.audio.KeySound
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardKeys
import org.furrysoftwarefoundation.fumokeyboard.core.ShortcutKey
import org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage
import org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle
import org.furrysoftwarefoundation.fumokeyboard.core.SwipeTrailColor
import org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode
import org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode
import org.furrysoftwarefoundation.fumokeyboard.core.SwipeTrailStyle

private val Context.keyboardDataStore by preferencesDataStore("keyboard_preferences")

enum class BackspaceSwipeMode { CHARACTERS, WORDS }

data class KeyboardSettings(
    val enabledKeyboards: List<EnabledKeyboard> = EnabledKeyboard.defaults,
    val activeKeyboardId: String = EnabledKeyboard.defaults.first().id,
    val darkTheme: Boolean = false,
    val followSystemTheme: Boolean = true,
    val suggestions: Boolean = true,
    val autoCorrection: Boolean = true,
    val nextWordSuggestions: Boolean = true,
    val emojiSuggestions: Boolean = true,
    val autoCapitalization: Boolean = true,
    val doubleSpacePeriod: Boolean = true,
    val blockPotentiallyOffensive: Boolean = true,
    val swipeTyping: Boolean = true,
    val backspaceSwipeMode: BackspaceSwipeMode = BackspaceSwipeMode.CHARACTERS,
    val swipeTrailStyle: SwipeTrailStyle = SwipeTrailStyle.GLOW,
    val swipeTrailColor: SwipeTrailColor = SwipeTrailColor.THEME,
    val swipeTrailThickness: Float = 4f,
    val swipeTrailTaper: Float = .8f,
    val swipeTrailHead: Boolean = true,
    val swipeTrailGlow: Boolean = true,
    val lowercaseSuggestions: Boolean = false,
    val personalization: Boolean = true,
    val contactSuggestions: Boolean = false,
    val keyPreview: Boolean = true,
    val keyboardKeys: KeyboardKeys = KeyboardKeys(),
    val keyEffectStyle: KeyEffectStyle = KeyEffectStyle.HIGHLIGHT,
    val showHitTestBorders: Boolean = false,
    val sound: Boolean = false,
    val keySound: KeySound = KeySound.SYSTEM,
    val soundVolume: Float = .5f,
    val vibration: Boolean = true,
    val splitLandscape: Boolean = false,
    val tabletLayoutMode: TabletLayoutMode = TabletLayoutMode.AUTO,
    val oneHandedMode: OneHandedMode = OneHandedMode.OFF,
    val heightScale: Float = 1f,
    val heightRevision: Long = 0L,
    // Distinguish a new system-picker choice from a stale subtype retained for
    // a native layout that has no framework subtype of its own.
    val lastFrameworkKeyboardId: String? = null,
) {
    val currentKeyboard: EnabledKeyboard
        get() = enabledKeyboards.firstOrNull { it.id == activeKeyboardId }
            ?: enabledKeyboards.first()
    val latinDictionaryLocale: String
        get() = enabledKeyboards.firstOrNull { it.language == InputLanguage.LATIN }?.locale
            ?: EnabledKeyboard.defaults.first().locale

    fun selecting(profile: EnabledKeyboard): KeyboardSettings =
        if (profile in enabledKeyboards) copy(activeKeyboardId = profile.id) else this
}

class KeyboardPreferences(context: Context) {
    private val context = context.createDeviceProtectedStorageContext()
    val settings: Flow<KeyboardSettings> = this.context.keyboardDataStore.data.map { values ->
        decode(values).also {
            // Optional framework subtype synchronization must not prevent the
            // saved keyboard settings from reaching the IME on vendor builds.
            try {syncSystemSubtypes(it.enabledKeyboards)}catch(failure:RuntimeException) {
                if(failure is kotlinx.coroutines.CancellationException)throw failure
                android.util.Log.w("FumoPreferences","Framework subtype synchronization failed",failure)
            }
        }
    }

    private fun syncSystemSubtypes(keyboards: List<EnabledKeyboard>) {
        val manager = context.getSystemService(InputMethodManager::class.java)
        val method =
            manager.inputMethodList.firstOrNull { it.packageName == context.packageName } ?: return
        val enabledIds = keyboards.map { it.id }.toSet()
        val desired = (0 until method.subtypeCount).map(method::getSubtypeAt)
            .filter { it.getExtraValueOf("ProfileId") in enabledIds }.map { it.hashCode() }.toSet()
        val current =
            manager.getEnabledInputMethodSubtypeList(method, false).map { it.hashCode() }.toSet()
        if (desired != current) manager.setExplicitlyEnabledInputMethodSubtypes(
            method.id,
            desired.toIntArray()
        )
    }

    suspend fun update(transform: (KeyboardSettings) -> KeyboardSettings) {
        context.keyboardDataStore.edit { target ->
            val before = decode(target)
            // All writers share an ordered height revision. Native drags supply
            // their request identity; settings sliders receive a fresh revision
            // inside the serialized transaction so delayed feedback cannot undo
            // either a drag or a later explicit settings change.
            val after = reconcileKeyboardHeight(before, transform(before), System.currentTimeMillis() * 1_000_000L)
            encode(target, after)
        }
    }

    private fun decode(p: Preferences) = KeyboardSettings(
        enabledKeyboards = EnabledKeyboard.decode(p[Keys.enabled]),
        activeKeyboardId = p[Keys.activeKeyboard] ?: EnabledKeyboard.defaults.first().id,
        lastFrameworkKeyboardId = p[Keys.lastFrameworkKeyboard],
        darkTheme = p[Keys.dark] ?: false,
        followSystemTheme = p[Keys.systemTheme] ?: true,
        suggestions = p[Keys.suggestions] ?: true,
        autoCorrection = p[Keys.autoCorrection] ?: true,
        nextWordSuggestions = p[Keys.nextWordSuggestions] ?: true,
        emojiSuggestions = p[Keys.emojiSuggestions] ?: true,
        autoCapitalization = p[Keys.autoCapitalization] ?: true,
        doubleSpacePeriod = p[Keys.doubleSpacePeriod] ?: true,
        blockPotentiallyOffensive = p[Keys.blockPotentiallyOffensive] ?: true,
        swipeTyping = p[Keys.swipeTyping] ?: true,
        backspaceSwipeMode = BackspaceSwipeMode.entries.firstOrNull { it.name == p[Keys.backspaceSwipeMode] }
            ?: BackspaceSwipeMode.CHARACTERS,
        swipeTrailStyle = SwipeTrailStyle.entries.firstOrNull { it.name == p[Keys.swipeTrailStyle] }
            ?: SwipeTrailStyle.GLOW,
        swipeTrailColor = SwipeTrailColor.entries.firstOrNull { it.name == p[Keys.swipeTrailColor] }
            ?: SwipeTrailColor.THEME,
        swipeTrailThickness = (p[Keys.swipeTrailThickness] ?: 4f).takeIf { it.isFinite() }
            ?.coerceIn(2f, 12f) ?: 4f,
        swipeTrailTaper = (p[Keys.swipeTrailTaper] ?: .8f).takeIf { it.isFinite() }
            ?.coerceIn(0f, 1f) ?: .8f,
        swipeTrailHead = p[Keys.swipeTrailHead] ?: (p[Keys.swipeTrailStyle] != "MINIMAL"),
        swipeTrailGlow = p[Keys.swipeTrailGlow] ?: ((p[Keys.swipeTrailStyle] ?: "GLOW") == "GLOW"),
        lowercaseSuggestions = p[Keys.lowercaseSuggestions] ?: false,
        personalization = p[Keys.personalization] ?: true,
        contactSuggestions = p[Keys.contacts] ?: false,
        keyPreview = p[Keys.preview] ?: true,
        keyboardKeys = KeyboardKeys(
            numberRow = p[Keys.numberRow] ?: false,
            passwordNumberRow = p[Keys.passwordNumberRow] ?: true,
            shortcut = ShortcutKey.entries.firstOrNull { it.name == p[Keys.shortcut] } ?: ShortcutKey.EMOJI,
            comma = p[Keys.comma] ?: true,
            period = p[Keys.period] ?: true,
            emojiRow = p[Keys.emojiRow] ?: false,
            symbolsEmojiRow = p[Keys.symbolsEmojiRow] ?: false,
            emojiScale = p[Keys.emojiScale]?.takeIf { it.isFinite() }?.coerceIn(.75f, 1.35f) ?: 1f,
        ),
        keyEffectStyle = KeyEffectStyle.entries.firstOrNull { it.name == p[Keys.keyEffectStyle] }
            ?: KeyEffectStyle.HIGHLIGHT,
        showHitTestBorders = p[Keys.hitTestBorders] ?: false,
        sound = p[Keys.sound] ?: false,
        keySound = KeySound.entries.firstOrNull { it.name == p[Keys.keySound] } ?: KeySound.SYSTEM,
        soundVolume = (p[Keys.soundVolume] ?: .5f).takeIf { it.isFinite() }?.coerceIn(0f, 1f)
            ?: .5f,
        vibration = p[Keys.vibration] ?: true,
        splitLandscape = p[Keys.split] ?: false,
        tabletLayoutMode = TabletLayoutMode.fromStoredValue(p[Keys.tabletLayout]),
        oneHandedMode = OneHandedMode.fromStoredValue(p[Keys.oneHanded]),
        heightScale = (p[Keys.height] ?: 1f).coerceIn(.75f, 1.4f),
        heightRevision = p[Keys.heightRevision] ?: 0L,
    )

    private fun encode(
        p: androidx.datastore.preferences.core.MutablePreferences,
        s: KeyboardSettings
    ) {
        p[Keys.enabled] = s.enabledKeyboards.joinToString(";") { it.id }
        p[Keys.activeKeyboard] = s.currentKeyboard.id
        if(s.lastFrameworkKeyboardId==null)p.remove(Keys.lastFrameworkKeyboard)
        else p[Keys.lastFrameworkKeyboard]=s.lastFrameworkKeyboardId
        p[Keys.dark] = s.darkTheme
        p[Keys.systemTheme] = s.followSystemTheme
        p[Keys.suggestions] = s.suggestions
        p[Keys.autoCorrection] = s.autoCorrection
        p[Keys.nextWordSuggestions] = s.nextWordSuggestions
        p[Keys.emojiSuggestions] = s.emojiSuggestions
        p[Keys.autoCapitalization] = s.autoCapitalization
        p[Keys.doubleSpacePeriod] = s.doubleSpacePeriod
        p[Keys.blockPotentiallyOffensive] = s.blockPotentiallyOffensive
        p[Keys.swipeTyping] = s.swipeTyping
        p[Keys.backspaceSwipeMode] = s.backspaceSwipeMode.name
        p[Keys.swipeTrailStyle] = s.swipeTrailStyle.name
        p[Keys.swipeTrailColor] = s.swipeTrailColor.name
        p[Keys.swipeTrailThickness] = s.swipeTrailThickness
        p[Keys.swipeTrailTaper] = s.swipeTrailTaper
        p[Keys.swipeTrailHead] = s.swipeTrailHead
        p[Keys.swipeTrailGlow] = s.swipeTrailGlow
        p[Keys.lowercaseSuggestions] = s.lowercaseSuggestions
        p[Keys.personalization] = s.personalization
        p[Keys.contacts] = s.contactSuggestions
        p[Keys.preview] = s.keyPreview
        p[Keys.numberRow] = s.keyboardKeys.numberRow
        p[Keys.passwordNumberRow] = s.keyboardKeys.passwordNumberRow
        p[Keys.shortcut] = s.keyboardKeys.shortcut.name
        p[Keys.comma] = s.keyboardKeys.comma
        p[Keys.period] = s.keyboardKeys.period
        p[Keys.emojiRow] = s.keyboardKeys.emojiRow
        p[Keys.symbolsEmojiRow] = s.keyboardKeys.symbolsEmojiRow
        p[Keys.emojiScale] = s.keyboardKeys.emojiScale
        p[Keys.keyEffectStyle] = s.keyEffectStyle.name
        p[Keys.hitTestBorders] = s.showHitTestBorders
        p[Keys.sound] = s.sound
        p[Keys.keySound] = s.keySound.name
        p[Keys.soundVolume] = s.soundVolume
        p[Keys.vibration] = s.vibration
        p[Keys.split] = s.splitLandscape
        p[Keys.tabletLayout] = s.tabletLayoutMode.name
        p[Keys.oneHanded] = s.oneHandedMode.name
        p[Keys.height] = s.heightScale
        p[Keys.heightRevision] = s.heightRevision
    }

    private object Keys {
        val enabled = stringPreferencesKey("enabled_keyboards")
        val activeKeyboard = stringPreferencesKey("active_keyboard_id")
        val lastFrameworkKeyboard = stringPreferencesKey("last_framework_keyboard_id")
        val dark = booleanPreferencesKey("dark_theme")
        val systemTheme = booleanPreferencesKey("follow_system_theme")
        val suggestions = booleanPreferencesKey("suggestions")
        val autoCorrection = booleanPreferencesKey("auto_correction")
        val nextWordSuggestions = booleanPreferencesKey("next_word_suggestions")
        val emojiSuggestions = booleanPreferencesKey("emoji_suggestions")
        val autoCapitalization = booleanPreferencesKey("auto_capitalization")
        val doubleSpacePeriod = booleanPreferencesKey("double_space_period")
        val blockPotentiallyOffensive = booleanPreferencesKey("block_potentially_offensive")
        val backspaceSwipeMode = stringPreferencesKey("backspace_swipe_mode")
        val swipeTyping = booleanPreferencesKey("two_finger_swipe_typing")
        val swipeTrailStyle = stringPreferencesKey("swipe_trail_style")
        val swipeTrailColor = stringPreferencesKey("swipe_trail_color")
        val swipeTrailThickness = floatPreferencesKey("swipe_trail_thickness")
        val swipeTrailTaper = floatPreferencesKey("swipe_trail_taper")
        val swipeTrailHead = booleanPreferencesKey("swipe_trail_head")
        val swipeTrailGlow = booleanPreferencesKey("swipe_trail_glow")
        val lowercaseSuggestions = booleanPreferencesKey("lowercase_suggestions")
        val personalization = booleanPreferencesKey("personalization")
        val contacts = booleanPreferencesKey("contact_suggestions")
        val preview = booleanPreferencesKey("key_preview")
        val numberRow = booleanPreferencesKey("number_row")
        val passwordNumberRow = booleanPreferencesKey("password_number_row")
        val shortcut = stringPreferencesKey("shortcut_key")
        val comma = booleanPreferencesKey("comma_key")
        val period = booleanPreferencesKey("period_key")
        val emojiRow = booleanPreferencesKey("emoji_row")
        val symbolsEmojiRow = booleanPreferencesKey("symbols_emoji_row")
        val emojiScale = floatPreferencesKey("emoji_scale")
        val keyEffectStyle = stringPreferencesKey("key_effect_style")
        val hitTestBorders = booleanPreferencesKey("show_hit_test_borders")
        val sound = booleanPreferencesKey("sound")
        val keySound = stringPreferencesKey("key_sound")
        val soundVolume = floatPreferencesKey("sound_volume")
        val vibration = booleanPreferencesKey("vibration")
        val split = booleanPreferencesKey("split_landscape")
        val tabletLayout = stringPreferencesKey("tablet_layout_mode")
        val oneHanded = stringPreferencesKey("one_handed_mode")
        val height = floatPreferencesKey("height_scale")
        val heightRevision = longPreferencesKey("height_revision")
    }
}
