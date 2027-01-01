package org.furrysoftwarefoundation.fumokeyboard.i18n

import android.content.Context
import java.text.NumberFormat

/** Format using the app locale, which may differ from the device or typing locale. */
fun Context.formatUiPercent(value: Double): String =
    NumberFormat.getPercentInstance(resources.configuration.locales[0]).format(value)
