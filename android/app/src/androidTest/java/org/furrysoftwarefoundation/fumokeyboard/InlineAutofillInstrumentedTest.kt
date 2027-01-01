package org.furrysoftwarefoundation.fumokeyboard

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.Intent
import android.graphics.Rect
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.util.Log
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class InlineAutofillInstrumentedTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val automation = instrumentation.uiAutomation

    @Test fun providerSuggestionFillsBothFieldsAndClearsWhenLeavingTheForm() {
        val originalProvider = shell("settings get secure autofill_service").trim()
        val originalIme = shell("settings get secure default_input_method").trim()
        val originalHardware = shell("settings get secure show_ime_with_hard_keyboard").trim()
        val info = automation.serviceInfo
        val originalFlags = info.flags
        info.flags = info.flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
        automation.serviceInfo = info
        try {
            val provider = "${instrumentation.targetContext.packageName}/${AutofillFixtureService::class.java.name}"
            shell("settings put secure autofill_service $provider")
            shell("settings put secure show_ime_with_hard_keyboard 1")
            shell("ime set org.furrysoftwarefoundation.fumokeyboard/.ime.FumoInputMethodService")
            instrumentation.startActivitySync(Intent(instrumentation.targetContext, AutofillFixtureActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
            click("Autofill password")
            waitUntil { automation.windows.any { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD } }
            click("Request inline autofill")
            val suggestion = waitFor("Fill test credentials")
            val bounds = Rect().also(suggestion::getBoundsInScreen)
            val keyboardBounds = Rect().also { rectangle ->
                automation.windows.first { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }.getBoundsInScreen(rectangle)
            }
            assertTrue("Suggestion is attached to the keyboard", keyboardBounds.contains(bounds))
            assertTrue("Normal keyboard toolbar remains below autofill", find("Open Bitwarden") != null)
            val screenshot = requireNotNull(automation.takeScreenshot())
            val directory = java.io.File(instrumentation.targetContext.getExternalFilesDir(null), "review").apply { mkdirs() }
            java.io.File(directory, "autofill-separate-row.png").outputStream().use {
                screenshot.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
            }
            screenshot.recycle()
            // The IME grows when the row attaches; query the chip again after
            // the screenshot instead of using its pre-layout coordinates.
            click("Fill test credentials")
            waitFor("fixture@example.invalid")
            click("Verify autofill")
            waitFor("Autofill complete")
            // Android suppresses a consumed dataset for the already-filled form.
            // A fresh form gives us an unselected, visible chip to test cleanup.
            instrumentation.startActivitySync(Intent(instrumentation.targetContext, AutofillFixtureActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
            click("Autofill password")
            waitUntil { automation.windows.any { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD } }
            click("Request inline autofill")
            waitFor("Fill test credentials")
            click("Ordinary field")
            waitUntil { find("Fill test credentials") == null }
            waitFor("Open Bitwarden")
        } finally {
            shell("input keyevent HOME")
            restoreSetting("autofill_service", originalProvider)
            restoreSetting("show_ime_with_hard_keyboard", originalHardware)
            if (originalIme.isNotBlank() && originalIme != "null") shell("ime set $originalIme")
            info.flags = originalFlags
            automation.serviceInfo = info
        }
    }

    private fun restoreSetting(name: String, value: String) {
        shell(if (value == "null") "settings delete secure $name" else "settings put secure $name $value")
    }

    private fun click(label: String) {
        val bounds = Rect().also(waitFor(label)::getBoundsInScreen)
        shell("input tap ${bounds.centerX()} ${bounds.centerY()}")
    }

    private fun find(label: String): AccessibilityNodeInfo? {
        fun visit(node: AccessibilityNodeInfo): AccessibilityNodeInfo? {
            if (node.text?.toString() == label || node.contentDescription?.toString() == label || node.hintText?.toString() == label) return node
            repeat(node.childCount) { index -> node.getChild(index)?.let { visit(it)?.let { found -> return found } } }
            return null
        }
        return automation.windows.firstNotNullOfOrNull { window -> window.root?.let(::visit) }
    }

    private fun waitFor(label: String): AccessibilityNodeInfo {
        var found: AccessibilityNodeInfo? = null
        try { waitUntil { find(label).also { found = it } != null } } catch (failure: AssertionError) {
            fun describe(node: AccessibilityNodeInfo, depth: Int = 0) {
                Log.i("FumoAutofillTest", "${" ".repeat(depth)} ${node.className}: ${node.text} / ${node.contentDescription}")
                repeat(node.childCount) { node.getChild(it)?.let { child -> describe(child, depth + 1) } }
            }
            automation.windows.forEach { window ->
                Log.i("FumoAutofillTest", "window ${window.type} ${window.title}")
                window.root?.let(::describe)
            }
            throw AssertionError("Missing $label", failure)
        }
        return requireNotNull(found) { "Missing $label" }
    }

    private fun waitUntil(condition: () -> Boolean) {
        val deadline = SystemClock.uptimeMillis() + 15_000
        while (SystemClock.uptimeMillis() < deadline) {
            if (condition()) return
            SystemClock.sleep(100)
        }
        assertTrue("Timed out waiting for autofill UI", condition())
    }

    private fun shell(command: String): String = ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command))
        .bufferedReader().use { it.readText() }
}
