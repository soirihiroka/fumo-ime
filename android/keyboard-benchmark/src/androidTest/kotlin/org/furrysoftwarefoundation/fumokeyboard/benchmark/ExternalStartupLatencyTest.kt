package org.furrysoftwarefoundation.fumokeyboard.benchmark

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList

/** The editor timestamps requests; native EGL timestamps establish presentation.
 * AX availability and animation completion remain separate observations.
 */
class ExternalStartupLatencyTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val automation = instrumentation.uiAutomation
    private val pkg = "org.furrysoftwarefoundation.fumokeyboard"
    // UiAutomation executes argv directly, unlike adb shell. Quote characters
    // would be stored literally by `settings put` or corrupt an IME component.
    private fun argument(value: String): String {
        require(value.isNotEmpty() && value.none(Char::isWhitespace))
        return value
    }
    private fun shell(command: String) = ParcelFileDescriptor.AutoCloseInputStream(
        automation.executeShellCommand(command)).bufferedReader().use { it.readText() }
    private fun await(message: String, condition: () -> Boolean) {
        val deadline = SystemClock.uptimeMillis() + 20_000
        while (!condition() && SystemClock.uptimeMillis() < deadline) SystemClock.sleep(2)
        assertTrue(message, condition())
    }
    private fun hasSpace(node: AccessibilityNodeInfo?): Boolean {
        if (node == null) return false
        if (node.packageName?.toString() == pkg &&
            (node.contentDescription?.toString() == "Space" || node.text?.toString() == "Space")) return true
        return (0 until node.childCount).any { hasSpace(node.getChild(it)) }
    }
    private fun keyboardKeysObserved() = automation.windows.asSequence()
        .filter { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }.mapNotNull { it.root }.any(::hasSpace)
    private fun pid() = shell("pidof $pkg").trim().split(' ').firstOrNull()?.toIntOrNull()

    @Test fun controlledStartupCohorts() {
        val args = InstrumentationRegistry.getArguments()
        assumeTrue("Run through utils/benchmark_android.py so settings/stores are backed up",
            args.getString("externalBenchmark") == "true")
        val rounds = args.getString("rounds", "3").toInt().also { require(it > 0) }
        val profile = requireNotNull(args.getString("profileId"))
        val hash = profile.toByteArray(Charsets.UTF_8).fold(2166136261u) { h, b -> (h xor b.toUByte().toUInt()) * 16777619u }
        val context = instrumentation.targetContext
        val channel = "startup-" + UUID.randomUUID()
        val ime = "$pkg/.ime.FumoInputMethodService"
        val previous = listOf("default_input_method", "enabled_input_methods", "selected_input_method_subtype",
            "show_ime_with_hard_keyboard", "input_methods_subtype_history")
            .associateWith { shell("settings get secure $it").trim() }
        val flags = automation.serviceInfo.flags
        val events = CopyOnWriteArrayList<JSONObject>()
        val rows = mutableListOf<String>()
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(unused: Context?, intent: Intent) {
                if (intent.getStringExtra("channel") != channel) return
                events += JSONObject().apply {
                    put("requestId", intent.getLongExtra("requestId", 0))
                    put("cohort", intent.getStringExtra("cohort"))
                    put("event", intent.getStringExtra("event"))
                    put("timestampNs", intent.getLongExtra("timestampNs", 0))
                    put("requestNs", intent.getLongExtra("requestNs", 0))
                    put("showing", intent.getBooleanExtra("showing", false))
                    put("imeBottom", intent.getIntExtra("imeBottom", 0))
                    put("editorPid", intent.getIntExtra("editorPid", 0))
                    put("activityInstance", intent.getStringExtra("activityInstance"))
                    put("connections", intent.getIntExtra("connections", 0))
                    put("editorFocused", intent.getBooleanExtra("editorFocused", false))
                    put("windowFocused", intent.getBooleanExtra("windowFocused", false))
                    put("attached", intent.getBooleanExtra("attached", false))
                    put("inputTargetReady", intent.getBooleanExtra("inputTargetReady", false))
                    put("windowFlags", intent.getIntExtra("windowFlags", 0))
                    put("softInputMode", intent.getIntExtra("softInputMode", 0))
                    put("animationObserved", intent.getBooleanExtra("animationObserved", false))
                }
            }
        }
        context.registerReceiver(receiver, android.content.IntentFilter("$pkg.PERF_STARTUP"), Context.RECEIVER_EXPORTED)
        var requestId = 0L
        var editorInstance: String? = null
        var launched = false
        var completed = false
        fun selectedIme() = shell("settings get secure default_input_method").trim()
        fun isFumo(value: String) = value == ime || value == "$pkg/$pkg.ime.FumoInputMethodService"
        fun identity(stage: String, id: Long = 0): JSONObject {
            val selected = selectedIme()
            val process = pid()
            return JSONObject().apply {
                put("event", "identity"); put("stage", stage); put("requestId", id)
                put("timestampNs", System.nanoTime()); put("selectedIme", selected)
                put("imePid", process ?: JSONObject.NULL)
            }.also { events += it }
        }
        fun request(show: Boolean, cohort: String): Long {
            val id = ++requestId
            context.sendBroadcast(Intent("$pkg.PERF_CONTROL").setPackage("$pkg.test")
                .putExtra("channel", channel).putExtra("requestId", id).putExtra("cohort", cohort)
                .putExtra("command", if (show) "startup-show" else "startup-hide"))
            await("Editor receives startup request $id") { events.any { it.optLong("requestId") == id && it.optString("event") == "request" } }
            return id
        }
        fun settled(id: Long) = events.lastOrNull { it.optLong("requestId") == id &&
            it.optString("event") in setOf("settled_after_animation", "settled_no_animation") }
        fun measure(cohort: String, expectedPid: Int? = null, activationNs: Long = 0) {
            assertTrue("Fumo must be selected before explicit show", isFumo(identity("before_show").getString("selectedIme")))
            val id = request(true, cohort)
            await("Show $cohort dispatches only after a served input target is ready") {
                events.any { it.optLong("requestId") == id && it.optString("event") == "show_dispatched" }
            }
            val ready = events.single { it.optLong("requestId") == id && it.optString("event") == "input_target_ready" }
            assertTrue(ready.toString(), ready.optBoolean("editorFocused") && ready.optBoolean("windowFocused") &&
                ready.optBoolean("attached") && ready.optBoolean("inputTargetReady") && ready.optInt("connections") > 0)
            assertEquals("Show must belong to the newly launched editor", editorInstance, ready.getString("activityInstance"))
            // Do not repeatedly wake the IME's main thread with virtual-node
            // queries while measuring opening. Actual first presentation comes
            // from native EGL/profile counters, independently of this check.
            await("Show $cohort completes its insets animation/fence") { settled(id) != null }
            await("Settled show $cohort exposes native keys") { keyboardKeysObserved() }
            val keysNs = System.nanoTime()
            assertTrue("The measured show cannot silently fall back to another IME", isFumo(identity("show_settled",id).getString("selectedIme")))
            val own = events.filter { it.optLong("requestId") == id }
            val requestEvent = own.first { it.optString("event") == "request" }
            fun timestamp(kind: String) = own.firstOrNull { it.optString("event") == kind }?.optLong("timestampNs") ?: 0L
            val firstInsets = own.firstOrNull { it.optString("event") == "insets" && it.optInt("imeBottom") > 0 }?.optLong("timestampNs") ?: 0L
            val imePid = requireNotNull(pid()) { "IME must be resident after show" }
            assertNotEquals("Independent benchmark must not instrument the IME", android.os.Process.myPid(), imePid)
            if (expectedPid != null) assertEquals("Resident cohort cannot silently restart the IME", expectedPid, imePid)
            assertTrue(requireNotNull(settled(id)).optInt("imeBottom") > 0)
            rows += listOf(cohort, id, requestEvent.optLong("requestNs"), firstInsets,
                timestamp("animation_start"), timestamp("animation_end"), timestamp("settled_no_animation"),
                keysNs, imePid, android.os.Process.myPid(), requestEvent.optInt("editorPid"), profile, hash.toLong(), activationNs,
                timestamp("input_target_ready"), timestamp("show_dispatched")).joinToString(",")
            val hide = request(false, "${cohort}_hide")
            await("Hide completes before next show") { settled(hide)?.optInt("imeBottom") == 0 }
        }
        try {
            automation.serviceInfo = automation.serviceInfo.apply { this.flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS }
            val fallback = shell("ime list -s").lineSequence().firstOrNull { it.isNotBlank() && !it.startsWith("$pkg/") }
                ?: error("A fallback IME is needed to stop only the inactive keyboard")
            shell("settings put secure show_ime_with_hard_keyboard 1")
            shell("ime set ${argument(fallback)}")
            assertFalse("The fallback must actually be selected before cold preparation",isFumo(selectedIme()))
            val launch = shell("am start -W -f 0x10008000 -n $pkg.test/$pkg.PerfEditorActivity --ez startupBenchmark true --es channel $channel --es receiverPackage ${context.packageName}")
            assertTrue(launch, launch.contains("Status: ok")); launched = true
            // The UUID channel identifies this newly launched fixture, rather
            // than an older CLEAR_TASK predecessor sharing the editor process.
            // It must own a focused, laid-out window before cold activation.
            await("New editor window is ready before method activation") {
                events.any { it.optString("event") == "editor_ready" && it.optBoolean("windowFocused") &&
                    it.optBoolean("attached") && it.optString("activityInstance").isNotBlank() }
            }
            editorInstance = events.single { it.optString("event") == "editor_ready" }.getString("activityInstance")
            // Stopping the SELECTED IME makes Android choose a fallback. Stop
            // only the inactive method, then timestamp explicit activation.
            // Activation can bind/precreate the service before editor.show;
            // report both clocks rather than claiming a cold show request.
            shell("ime enable $ime")
            identity("before_inactive_force_stop")
            shell("am force-stop $pkg")
            val stopped = identity("after_inactive_force_stop")
            assertTrue("An inactive cold IME must have no process", stopped.isNull("imePid"))
            assertFalse("Stopping Fumo must occur while a fallback is selected", isFumo(stopped.getString("selectedIme")))
            val activationNs = System.nanoTime()
            events += JSONObject().apply {put("event","method_activation_request");put("timestampNs",activationNs);put("profileId",profile)}
            shell("ime set $ime")
            assertTrue("Method activation selects Fumo",isFumo(identity("after_method_activation").getString("selectedIme")))
            measure("cold_method_activation", activationNs = activationNs)
            val resident = requireNotNull(pid())
            measure("warm_service", resident)
            repeat(rounds) { measure("hide_show_${it + 1}", resident) }
            completed = true
        } finally {
            // No editor content is collected. All timestamps use MONOTONIC;
            // actual presentation must be joined from the native EGL trace.
            try {
            context.cacheDir.resolve("external-startup-events.jsonl").writeText(events.joinToString("\n") + "\n")
            context.cacheDir.resolve("external-startup-samples.csv").writeText(
                "cohort,requestId,showRequestNs,firstInsetsNs,animationStartNs,animationEndNs,noAnimationSettledNs,firstKeysObservedNs,imePid,driverPid,editorPid,profileId,profileHash,activationRequestNs,inputTargetReadyNs,showDispatchedNs\n" + rows.joinToString("\n") + "\n")
            context.cacheDir.resolve("external-startup-performance.txt").writeText(
                "completed=$completed shows=${rows.size} profile=$profile profileHash=$hash\n" +
                "cold_method_activation=PID absent before method selection; activationRequestNs includes method activation/binding; showRequestNs is the later explicit editor request and may use a prebound service\n" +
                "warm_service=first reshow in that same service/PID; hide_show=additional resident repetitions\n" +
                "showRequestNs precedes all window-mode/focus preparation and served-input fences; inputTargetReadyNs/showDispatchedNs are additional diagnostics and exclude no cost from primary timing\n" +
                "firstKeysObservedNs is post-settlement AX validation, never earliest key availability or presentation; no AX polling runs during opening\n" +
                "firstInsets is not presentation; animationEnd is the actual editor callback; noAnimationSettled is a separate two-frame fence when no animation callback occurred\n")
            } finally {
            var cleanupFailure: Throwable? = null
            fun restore(operation: () -> Unit) {try {operation()} catch(error: Throwable) {
                cleanupFailure?.addSuppressed(error) ?: run {cleanupFailure=error}
            }}
            if (launched) restore {context.sendBroadcast(Intent("$pkg.PERF_CONTROL").setPackage("$pkg.test")
                .putExtra("channel", channel).putExtra("command", "startup-finish"))
            }
            restore {context.unregisterReceiver(receiver)}
            previous["default_input_method"]?.takeIf { it.isNotBlank() && it != "null" }?.let { restore {
                shell("ime set ${argument(it)}")
                assertEquals("Selected IME is restored exactly",it,selectedIme())
            } }
            for ((key, value) in previous.filterKeys { it != "default_input_method" }) {
                restore {
                    shell(if (value == "null") "settings delete secure $key" else "settings put secure $key ${argument(value)}")
                    assertEquals("Secure setting $key is restored exactly",value,shell("settings get secure $key").trim())
                }
            }
            restore {automation.serviceInfo = automation.serviceInfo.apply { this.flags = flags }}
            cleanupFailure?.let {throw it}
            }
        }
    }
}
