@file:Suppress("DEPRECATION")

package org.furrysoftwarefoundation.fumokeyboard

import android.app.Activity
import android.app.PendingIntent
import android.app.assist.AssistStructure
import android.content.Intent
import android.os.Bundle
import android.os.CancellationSignal
import android.service.autofill.AutofillService
import android.service.autofill.Dataset
import android.service.autofill.FillCallback
import android.service.autofill.FillRequest
import android.service.autofill.FillResponse
import android.service.autofill.InlinePresentation
import android.service.autofill.SaveCallback
import android.service.autofill.SaveRequest
import android.text.InputType
import android.view.View
import android.view.autofill.AutofillId
import android.view.autofill.AutofillManager
import android.view.autofill.AutofillValue
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.RemoteViews
import android.widget.TextView
import androidx.autofill.inline.v1.InlineSuggestionUi

/** Debug-only Android autofill fixture. Uses synthetic credentials, never a real vault. */
class AutofillFixtureActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val form = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(24, 64, 24, 24)
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_YES
        }
        val username = EditText(this).apply {
            id = View.generateViewId()
            hint = "Autofill username"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            setAutofillHints(View.AUTOFILL_HINT_USERNAME)
        }
        val password = EditText(this).apply {
            id = View.generateViewId()
            hint = "Autofill password"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setAutofillHints(View.AUTOFILL_HINT_PASSWORD)
        }
        val ordinary = EditText(this).apply {
            id = View.generateViewId()
            hint = "Ordinary field"
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        val status = TextView(this).apply { text = "Not filled" }
        form.addView(username)
        form.addView(password)
        form.addView(Button(this).apply {
            isAllCaps = false
            text = "Request inline autofill"
            setOnClickListener {
                password.requestFocus()
                getSystemService(AutofillManager::class.java).requestAutofill(password)
            }
        })
        form.addView(Button(this).apply {
            isAllCaps = false
            text = "Verify autofill"
            setOnClickListener {
                status.text = if (username.text.toString() == TEST_USERNAME && password.text.toString() == TEST_PASSWORD)
                    "Autofill complete" else "Autofill missing"
            }
        })
        form.addView(ordinary)
        form.addView(status)
        setContentView(form)
    }
}

class AutofillFixtureService : AutofillService() {
    // Public InlineSuggestionUi.Content inherits getSlice from a restricted base.
    @android.annotation.SuppressLint("RestrictedApi")
    override fun onFillRequest(request: FillRequest, cancellationSignal: CancellationSignal, callback: FillCallback) {
        val spec = request.inlineSuggestionsRequest?.inlinePresentationSpecs?.firstOrNull()
        if (spec == null) { callback.onFailure("IME did not request inline suggestions"); return }
        val fields = mutableMapOf<String, AutofillId>()
        fun visit(node: AssistStructure.ViewNode) {
            node.autofillId?.let { id -> node.autofillHints?.forEach { fields[it] = id } }
            repeat(node.childCount) { visit(node.getChildAt(it)) }
        }
        val structure = request.fillContexts.last().structure
        if (structure.activityComponent.packageName != packageName) { callback.onSuccess(null); return }
        repeat(structure.windowNodeCount) { visit(structure.getWindowNodeAt(it).rootViewNode) }
        val username = fields[View.AUTOFILL_HINT_USERNAME]
        val password = fields[View.AUTOFILL_HINT_PASSWORD]
        if (username == null || password == null) { callback.onSuccess(null); return }
        val attribution = PendingIntent.getActivity(this, 0, Intent(this, AutofillFixtureActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val content = InlineSuggestionUi.newContentBuilder(attribution)
            .setTitle("Fumo autofill test account").setSubtitle("Test provider")
            .setContentDescription("Fill test credentials").build()
        val inline = InlinePresentation(content.slice, spec, false)
        val menu = RemoteViews(packageName, android.R.layout.simple_list_item_1).apply {
            setTextViewText(android.R.id.text1, "Fallback test account")
        }
        val dataset = Dataset.Builder()
            .setValue(username, AutofillValue.forText(TEST_USERNAME), menu, inline)
            .setValue(password, AutofillValue.forText(TEST_PASSWORD), menu, inline)
            .build()
        callback.onSuccess(FillResponse.Builder().addDataset(dataset).build())
    }

    override fun onSaveRequest(request: SaveRequest, callback: SaveCallback) = callback.onSuccess()
}

private const val TEST_USERNAME = "fixture@example.invalid"
private const val TEST_PASSWORD = "Synthetic-test-password-42"
