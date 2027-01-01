package org.furrysoftwarefoundation.fumokeyboard.audio

import org.furrysoftwarefoundation.fumokeyboard.R
import androidx.annotation.StringRes

enum class KeySound(@StringRes val label: Int, @StringRes val description: Int, val resource: Int?) {
    SYSTEM(R.string.ui_system, R.string.ui_android_s_classic_key_click, null),
    MECHANICAL(R.string.ui_mechanical, R.string.ui_crisp_switch_click, R.raw.key_mechanical),
    SOFT(R.string.ui_soft, R.string.ui_gentle_low_tap, R.raw.key_soft),
    TYPEWRITER(R.string.ui_typewriter, R.string.ui_a_snappy_double_clack, R.raw.key_typewriter),
    BUBBLE(R.string.ui_bubble, R.string.ui_a_playful_pop, R.raw.key_bubble),
    CHIME(R.string.ui_chime, R.string.ui_a_light_bell_tone, R.raw.key_chime),
    ARCADE(R.string.ui_arcade, R.string.ui_a_retro_electronic_blip, R.raw.key_arcade),
    FUMO(R.string.ui_fumo, R.string.ui_the_familiar_fumo_sound, R.raw.fumo),
}
