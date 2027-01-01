package org.furrysoftwarefoundation.fumokeyboard

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.Intent
import android.graphics.Rect
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.util.Log
import android.view.InputDevice
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference

/** Real Android clocks and raw input. No Compose test rule or simulated frame clock. */
class RealtimeInputLatencyTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private var automation = instrumentation.uiAutomation
    private fun shell(command: String) = ParcelFileDescriptor.AutoCloseInputStream(
        automation.executeShellCommand(command)).bufferedReader().use { it.readText() }
    private fun await(message: String, test: () -> Boolean) {
        val deadline = SystemClock.uptimeMillis() + 15_000
        while (!test() && SystemClock.uptimeMillis() < deadline) SystemClock.sleep(2)
        assertTrue(message, test())
    }
    private fun find(node: AccessibilityNodeInfo?, label: String): Rect? {
        if (node == null) return null
        if (node.contentDescription?.toString() == label || node.text?.toString() == label) return Rect().also(node::getBoundsInScreen)
        for (i in 0 until node.childCount) find(node.getChild(i), label)?.let { return it }
        return null
    }
    private fun bounds(label: String): Rect? = automation.windows
        .asSequence().mapNotNull { find(it.root, label) }.firstOrNull()

    @Test fun realPointerToEditorAndFrameLatency() {
        val context = instrumentation.targetContext
        val arguments = InstrumentationRegistry.getArguments()
        val initialText = arguments.getString("initialText", "")
        val contextHint = arguments.getString("selectHint")
        val word = arguments.getString("word", "actuallykeyboard")
        val swipeWords = arguments.getString("swipeWords")?.split(',')
        val letters = swipeWords?.joinToString("") ?: word
        require(letters.isNotEmpty() && letters.length <= 128 && letters.all { it in 'a'..'z' || it == '\'' })
        val preferences = KeyboardPreferences(context)
        val previous = runBlocking { preferences.settings.first() }
        val previousIme = shell("settings get secure default_input_method").trim()
        val ime = "org.furrysoftwarefoundation.fumokeyboard/.ime.FumoInputMethodService"
        val originalFlags = automation.serviceInfo.flags
        automation.serviceInfo = automation.serviceInfo.apply {
            flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
        }
        val pendingEdits = java.util.concurrent.ConcurrentLinkedQueue<Pair<String, Long>>()
        val burstSamples = java.util.concurrent.CopyOnWriteArrayList<Double>()
        val text = AtomicReference(initialText)
        val changedAt = AtomicLong()
        val channel = java.util.UUID.randomUUID().toString()
        val receiver = object : android.content.BroadcastReceiver() {
            override fun onReceive(receivedContext: android.content.Context?, intent: Intent) {
                if (intent.getStringExtra("channel") != channel) return
                assertNotEquals("Editor and IME must use independent main threads", android.os.Process.myPid(), intent.getIntExtra("editorPid", -1))
                text.set(intent.getStringExtra("text").orEmpty())
                changedAt.set(intent.getLongExtra("changed", 0))
                val expected = pendingEdits.peek()
                if (expected != null && expected.first == text.get()) {
                    pendingEdits.poll()
                    burstSamples += (changedAt.get() - expected.second) / 1e6
                } else if (expected != null) {
                    Log.i("FumoRealtime", "Burst observer expected=${expected.first} received=${text.get()} pending=${pendingEdits.size}")
                }
            }
        }
        context.registerReceiver(receiver, android.content.IntentFilter("org.furrysoftwarefoundation.fumokeyboard.PERF_TEXT"), android.content.Context.RECEIVER_EXPORTED)
        var editorLaunched = false
        try {
            runBlocking { preferences.update { it.copy(enabledKeyboards = EnabledKeyboard.defaults,
                autoCorrection = false, personalization = false,
                swipeTyping = if (swipeWords != null) true else it.swipeTyping,
                keyEffectStyle = KeyEffectStyle.valueOf(InstrumentationRegistry.getArguments().getString("effect", "BOUNCE")),
                keyPreview = InstrumentationRegistry.getArguments().getString("preview", "true").toBoolean()).selecting(EnabledKeyboard.defaults.first()) } }
            // Instrumentation replaces the target process. Rebind its service
            // rather than relying on Android to revive an already-selected IME.
            shell("ime disable $ime")
            shell("ime enable $ime"); shell("ime set $ime")
            val initial = android.util.Base64.encodeToString(initialText.toByteArray(Charsets.UTF_8), android.util.Base64.NO_WRAP)
            val initialArgument = if (initial.isEmpty()) "" else " --es initialBase64 $initial"
            val launch = shell("am start -W -f 0x10008000 -n org.furrysoftwarefoundation.fumokeyboard.test/org.furrysoftwarefoundation.fumokeyboard.PerfEditorActivity --es channel $channel$initialArgument")
            assertTrue(launch, launch.contains("Status: ok"))
            editorLaunched = true
            // Focus the native field like a user; no test-clock manipulation.
            SystemClock.sleep(500)
            shell("input tap 400 400")
            run {
                var nextFocusAttempt = 0L
                await("Keyboard must appear") {
                    if (bounds("a") != null) true else {
                        if (SystemClock.uptimeMillis() >= nextFocusAttempt) {
                            shell("input tap 400 400")
                            nextFocusAttempt = SystemClock.uptimeMillis() + 500
                        }
                        false
                    }
                }
                SystemClock.sleep(700) // Let Android's IME window/insets entrance settle.
                if (arguments.getString("gesture") == "LANGUAGE") {
                    val density = context.resources.displayMetrics.density
                    val width = context.resources.displayMetrics.widthPixels
                    val space = requireNotNull(bounds("Space"))
                    val top = requireNotNull(bounds("q")).top
                    automation = instrumentation.getUiAutomation(android.app.UiAutomation.FLAG_DONT_USE_ACCESSIBILITY)
                    val input = context.getSystemService(android.hardware.input.InputManager::class.java)
                    val inject = android.hardware.input.InputManager::class.java.getMethod("injectInputEvent",
                        android.view.InputEvent::class.java, Int::class.javaPrimitiveType)
                    automation.adoptShellPermissionIdentity("android.permission.INJECT_EVENTS")
                    try { repeat(3) {
                        for ((fraction, target) in listOf(.75f to "1002", .25f to "1001")) {
                            val down = SystemClock.uptimeMillis()
                            fun pointer(action: Int, x: Float, y: Float) {
                                val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0)
                                event.source = InputDevice.SOURCE_TOUCHSCREEN
                                try { assertEquals(true, inject.invoke(input, event, 0)) }
                                finally { event.recycle() }
                            }
                            pointer(MotionEvent.ACTION_DOWN, space.exactCenterX(), space.exactCenterY())
                            SystemClock.sleep(60)
                            pointer(MotionEvent.ACTION_MOVE, space.exactCenterX(), space.exactCenterY() - 30f * density)
                            SystemClock.sleep(60)
                            val y = top - 120f * density
                            pointer(MotionEvent.ACTION_MOVE, width * (1f - fraction), y)
                            SystemClock.sleep(60)
                            pointer(MotionEvent.ACTION_MOVE, width * fraction, y)
                            SystemClock.sleep(60)
                            pointer(MotionEvent.ACTION_UP, width * fraction, y)
                            await("Real-clock upward chooser must select $target") {
                                shell("settings get secure selected_input_method_subtype").trim() == target
                            }
                        }
                    } } finally { automation.dropShellPermissionIdentity() }
                    assertEquals("Language gestures must not insert text", initialText, text.get())
                    Log.i("FumoRealtime", "Real-clock upward language chooser passed six switches")
                    return
                }
                if (contextHint != null) {
                    await("Offline hint $contextHint must appear") { bounds(contextHint) != null }
                    val suggestion = requireNotNull(bounds(contextHint))
                    shell("input tap ${suggestion.centerX()} ${suggestion.centerY()}")
                    val expected = initialText.trimEnd() + " " + contextHint + " "
                    await("Offline hint must commit as a separate word") { text.get() == expected }
                    Log.i("FumoRealtime", "Offline context hint appeared and committed correctly")
                    return
                }
                val positions = ((letters + "warm").map { it.toString() } + "Delete").distinct().associateWith { label ->
                    requireNotNull(bounds(label)) { "Missing key $label" }
                }
                // The accessibility tree is needed only to locate keys. Leave
                // it out of timing: observing every animated node changes the
                // app's semantics/rendering workload significantly.
                automation = instrumentation.getUiAutomation(android.app.UiAutomation.FLAG_DONT_USE_ACCESSIBILITY)
                fun tap(label: String): Double {
                    val rect = positions.getValue(label)
                    val old = text.get()
                    val down = SystemClock.uptimeMillis()
                    fun inject(action: Int) {
                        val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, rect.exactCenterX(), rect.exactCenterY(), 0)
                        event.source = InputDevice.SOURCE_TOUCHSCREEN
                        try { assertTrue(automation.injectInputEvent(event, true)) } finally { event.recycle() }
                    }
                    inject(MotionEvent.ACTION_DOWN)
                    changedAt.set(0)
                    val begin = System.nanoTime()
                    inject(MotionEvent.ACTION_UP)
                    await("$label must reach the editor") { text.get() != old && changedAt.get() > 0 }
                    return (changedAt.get() - begin) / 1e6
                }
                if (swipeWords != null) {
                    var expected = ""
                    for (swipeWord in swipeWords) {
                        val points = swipeWord.map { positions.getValue(it.toString()) }
                        val down = SystemClock.uptimeMillis()
                        fun inject(action: Int, x: Float, y: Float) {
                            val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0)
                            event.source = InputDevice.SOURCE_TOUCHSCREEN
                            try { assertTrue(automation.injectInputEvent(event, true)) } finally { event.recycle() }
                        }
                        inject(MotionEvent.ACTION_DOWN, points.first().exactCenterX(), points.first().exactCenterY())
                        for (i in 1 until points.size) {
                            val from = points[i - 1]; val to = points[i]
                            for (step in 1..9) {
                                SystemClock.sleep(10)
                                val t = step / 9f
                                inject(MotionEvent.ACTION_MOVE,
                                    from.exactCenterX() + (to.exactCenterX() - from.exactCenterX()) * t,
                                    from.exactCenterY() + (to.exactCenterY() - from.exactCenterY()) * t)
                            }
                        }
                        inject(MotionEvent.ACTION_UP, points.last().exactCenterX(), points.last().exactCenterY())
                        expected += (if (expected.isEmpty()) "" else " ") + swipeWord
                        await("Swipe must produce '$expected', received '${text.get()}'") { text.get() == expected }
                    }
                    Log.i("FumoRealtime", "Real-clock swipes passed: $expected")
                    return
                }
                for (label in "warm".map { it.toString() } + List(4) { "Delete" }) { tap(label); SystemClock.sleep(80) }
                SystemClock.sleep(700)
                shell("dumpsys gfxinfo org.furrysoftwarefoundation.fumokeyboard reset")
                val samples = mutableListOf<Double>()
                val burst = arguments.getString("burst", "false").toBoolean()
                var expectedText = ""
                // The public two-argument API waits for window animations even
                // with sync=false. Use Android's TestApi overload for cadence.
                val rapidInject = if (burst) android.app.UiAutomation::class.java.getMethod(
                    "injectInputEvent", android.view.InputEvent::class.java,
                    Boolean::class.javaPrimitiveType, Boolean::class.javaPrimitiveType) else null
                if (burst) File(context.cacheDir, "burst-running").writeText("ready")
                val burstStart = SystemClock.uptimeMillis()
                var emitted = 0
                repeat(arguments.getString("rounds", "3").toInt()) {
                    for (label in word.map { it.toString() } + List(word.length) { "Delete" }) {
                        if (burst) {
                            val rect = positions.getValue(label)
                            val down = SystemClock.uptimeMillis()
                            fun inject(action: Int) {
                                val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action,
                                    rect.exactCenterX(), rect.exactCenterY(), 0)
                                event.source = InputDevice.SOURCE_TOUCHSCREEN
                                try { assertEquals(true, requireNotNull(rapidInject).invoke(automation, event, false, false)) } finally { event.recycle() }
                            }
                            expectedText = if (label == "Delete") expectedText.dropLast(1) else expectedText + label
                            pendingEdits += expectedText to System.nanoTime()
                            inject(MotionEvent.ACTION_DOWN)
                            SystemClock.sleep(10)
                            inject(MotionEvent.ACTION_UP)
                            emitted++
                            val remaining = burstStart + emitted * 100 - SystemClock.uptimeMillis()
                            if (remaining > 0) SystemClock.sleep(remaining)

                        } else {
                            samples += tap(label)
                            SystemClock.sleep(80)
                        }
                    }
                    if (!burst) assertEquals("", text.get())
                }
                if (burst) {
                    val durationMs = SystemClock.uptimeMillis() - burstStart
                    val rate = emitted * 1000.0 / durationMs
                    Log.i("FumoRealtime", "burstCadence edits=$emitted durationMs=$durationMs keysPerSecond=$rate")
                    assertTrue("Harness must deliver at least nine keys/second: $rate", rate >= 9.0)
                    Log.i("FumoRealtime", "Burst completed finalText=${text.get()} pending=${pendingEdits.size}")
                    await("Every rapid edit must arrive in order; ${pendingEdits.size} pending") { pendingEdits.isEmpty() }
                    assertEquals(arguments.getString("rounds", "3").toInt() * word.length * 2, burstSamples.size)
                    assertEquals("", text.get())
                    samples += burstSamples
                }
                SystemClock.sleep(700)
                samples.sort()
                val result = "${if (burst) "downToEditor" else "releaseToEditor"} burst=$burst n=${samples.size} p50=${samples[samples.size/2]} p95=${samples[samples.size*95/100]} max=${samples.last()} ms"
                Log.i("FumoRealtime", result)
                File(context.cacheDir, "realtime-input-performance.txt").writeText(result + "\n" + shell("dumpsys gfxinfo org.furrysoftwarefoundation.fumokeyboard framestats"))
            }
        } finally {
            File(context.cacheDir, "burst-running").delete()
            context.unregisterReceiver(receiver)
            if (editorLaunched) {
                shell("input keyevent KEYCODE_BACK")
                shell("input keyevent KEYCODE_BACK")
            }
            runBlocking { preferences.update {current->previous.copy(heightRevision=current.heightRevision)} }
            if (previousIme.isNotEmpty() && previousIme != "null") shell("ime set $previousIme")
            automation = instrumentation.uiAutomation
            automation.serviceInfo = automation.serviceInfo.apply { flags = originalFlags }
        }
    }
}
