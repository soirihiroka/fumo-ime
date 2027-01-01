package org.furrysoftwarefoundation.fumokeyboard.ime

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.drawable.Icon
import android.os.Bundle
import android.util.Size
import android.view.ViewGroup
import android.view.inputmethod.InlineSuggestionsRequest
import android.view.inputmethod.InlineSuggestionsResponse
import android.widget.inline.InlineContentView
import android.widget.inline.InlinePresentationSpec
import androidx.autofill.inline.UiVersions
import androidx.autofill.inline.common.ImageViewStyle
import androidx.autofill.inline.common.TextViewStyle
import androidx.autofill.inline.common.ViewStyle
import androidx.autofill.inline.v1.InlineSuggestionUi
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.ui.graphics.toArgb
import androidx.compose.material3.dynamicLightColorScheme
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.furrysoftwarefoundation.fumokeyboard.R
import kotlin.math.roundToInt

/** Hosts opaque provider-owned surfaces. Never extracts or stores autofill content. */
internal class InlineAutofill(private val context: Context) {
    private var revision = 0L
    private val content = MutableStateFlow<List<InlineContentView>>(emptyList())
    val views = content.asStateFlow()

    fun clear() {
        revision++
        content.value = emptyList()
    }

    // AndroidX documents these inherited setters in InlineSuggestionUi's public
    // styling example, but 1.3.0 marks their declaring BaseBuilder as restricted.
    @SuppressLint("RestrictedApi")
    fun request(uiExtras: Bundle, dark: Boolean): InlineSuggestionsRequest? {
        if (UiVersions.INLINE_UI_VERSION_1 !in UiVersions.getVersions(uiExtras)) return null
        val colors = if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        val density = context.resources.displayMetrics.density
        fun px(dp: Int) = (dp * density).roundToInt()
        val style = InlineSuggestionUi.newStyleBuilder()
            .setChipStyle(
                ViewStyle.Builder()
                    .setBackground(
                        Icon.createWithResource(context, R.drawable.autofill_chip_background)
                            .setTint(colors.secondaryContainer.toArgb())
                    )
                    .setPadding(px(12), 0, px(12), 0).build()
            )
            .setTitleStyle(
                TextViewStyle.Builder().setTextColor(colors.onSecondaryContainer.toArgb())
                    .setTextSize(14f).build()
            )
            .setSubtitleStyle(
                TextViewStyle.Builder().setTextColor(colors.onSecondaryContainer.toArgb())
                    .setTextSize(12f).build()
            )
            .setStartIconStyle(
                ImageViewStyle.Builder()
                    .setTintList(ColorStateList.valueOf(colors.onSecondaryContainer.toArgb()))
                    .build()
            )
            .setEndIconStyle(
                ImageViewStyle.Builder()
                    .setTintList(ColorStateList.valueOf(colors.onSecondaryContainer.toArgb()))
                    .build()
            )
            .build()
        val spec = InlinePresentationSpec.Builder(Size(0, px(40)), Size(px(320), px(40)))
            .setStyle(UiVersions.newStylesBuilder().addStyle(style).build()).build()
        return InlineSuggestionsRequest.Builder(listOf(spec))
            .setMaxSuggestionCount(InlineSuggestionsRequest.SUGGESTION_COUNT_UNLIMITED)
            .build()
    }

    fun accept(response: InlineSuggestionsResponse): Boolean {
        clear()
        val batch = revision
        // Completion order may differ from provider ranking. Preserve that ranking.
        val inflated = arrayOfNulls<InlineContentView>(response.inlineSuggestions.size)
        response.inlineSuggestions.forEachIndexed { index, suggestion ->
            val height = suggestion.info.inlinePresentationSpec.minSize.height
            suggestion.inflate(
                context,
                Size(ViewGroup.LayoutParams.WRAP_CONTENT, height),
                context.mainExecutor
            ) { view ->
                if (batch == revision) {
                    inflated[index] = view
                    content.value = inflated.filterNotNull()
                }
            }
        }
        return true
    }
}

/** Android owns the provider's opaque credential surfaces. */
internal fun inlineAutofillStrip(context: Context, views: List<InlineContentView>): android.view.View? {
    if(views.isEmpty()) return null
    val density=context.resources.displayMetrics.density
    val row=android.widget.LinearLayout(context).apply {
        orientation=android.widget.LinearLayout.HORIZONTAL;gravity=android.view.Gravity.CENTER_VERTICAL
        setPadding((8*density).roundToInt(),0,(8*density).roundToInt(),0)
    }
    views.forEach { view ->
        (view.parent as? ViewGroup)?.removeView(view)
        // inflate() supplies the provider's exact measured surface size. Opaque
        // InlineContentView cannot measure WRAP_CONTENT from its remote pixels.
        val supplied=view.layoutParams
        row.addView(view,android.widget.LinearLayout.LayoutParams(supplied.width,supplied.height).apply {
            marginEnd=(8*density).roundToInt()
        })
    }
    return android.widget.HorizontalScrollView(context).apply {
        contentDescription=context.getString(R.string.ui_autofill_suggestions);isHorizontalScrollBarEnabled=false
        addView(row,ViewGroup.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,ViewGroup.LayoutParams.MATCH_PARENT))
    }
}
