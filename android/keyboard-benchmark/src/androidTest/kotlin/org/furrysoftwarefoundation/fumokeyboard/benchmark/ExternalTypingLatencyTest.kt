package org.furrysoftwarefoundation.fumokeyboard.benchmark

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.UiAutomation
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.Rect
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.util.Log
import android.view.InputDevice
import android.view.InputEvent
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import java.util.UUID
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicReference
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicInteger

/** Drives the installed debug IME without putting instrumentation into its process.
 * Configure KeyboardBenchmarkSetupTest first; save/restore app preferences via adb.
 */
class ExternalTypingLatencyTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private var automation = instrumentation.uiAutomation
    private val pkg = "org.furrysoftwarefoundation.fumokeyboard"
    private fun shell(command: String) = ParcelFileDescriptor.AutoCloseInputStream(
        automation.executeShellCommand(command)).bufferedReader().use { it.readText() }
    private fun find(node: AccessibilityNodeInfo?, label: String): Rect? {
        if (node == null) return null
        if (node.contentDescription?.toString() == label) return Rect().also(node::getBoundsInScreen)
        for (i in 0 until node.childCount) find(node.getChild(i), label)?.let { return it }
        return null
    }
    // During IME replacement, accessibility can still expose the previous IME's
    // identically named keys. Never cache another keyboard's screen coordinates.
    private fun bounds(label: String) = automation.windows.asSequence().mapNotNull { it.root }
        .filter { it.packageName?.toString() == pkg }.mapNotNull { find(it, label) }.firstOrNull()
    private fun await(message: String, ready: () -> Boolean) {
        val end = SystemClock.uptimeMillis() + 15000
        while (!ready() && SystemClock.uptimeMillis() < end) SystemClock.sleep(2)
        assertTrue(message, ready())
    }
    @Test fun sustainedTypingFromIndependentProcess() {
        org.junit.Assume.assumeTrue("Use utils/benchmark_android.py to configure and restore preferences",
            InstrumentationRegistry.getArguments().getString("externalBenchmark") == "true")
        val locale = InstrumentationRegistry.getArguments().getString("locale", "en-US")
        require(locale.matches(Regex("[a-z]{2,3}-[A-Z]{2}"))) {"Invalid benchmark locale"}
        val sentences = InstrumentationRegistry.getArguments().getString("capitalization", "NONE") == "SENTENCES"
        val prefix = if (sentences) "prefix " else ""
        val context = instrumentation.targetContext
        val channel = UUID.randomUUID().toString()
        val previousIme = shell("settings get secure default_input_method").trim()
        val flags = automation.serviceInfo.flags
        data class Edit(val text: String, val down: Long, val release: AtomicLong = AtomicLong())
        val pending = ConcurrentLinkedQueue<Edit>()
        val samples = CopyOnWriteArrayList<Double>()
        val releaseSamples = CopyOnWriteArrayList<Double>()
        val rows = CopyOnWriteArrayList<String>()
        val text = AtomicReference(prefix)
        val capsQueries = AtomicInteger(-1)
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context?, intent: Intent) {
                if (intent.getStringExtra("channel") != channel) return
                text.set(intent.getStringExtra("text").orEmpty())
                capsQueries.set(intent.getIntExtra("capsQueries", -1))
                pending.peek()?.takeIf { it.text == text.get() }?.let {
                    pending.poll()
                    val changed = intent.getLongExtra("changed", 0)
                    samples += (changed - it.down) / 1e6
                    releaseSamples += (changed - it.release.get()) / 1e6
                    rows += "${samples.size},${it.down},${it.release.get()},$changed,${it.text}"

                }
            }
        }
        context.registerReceiver(receiver, android.content.IntentFilter("$pkg.PERF_TEXT"), Context.RECEIVER_EXPORTED)
        var launched = false
        var completed = false
        var requested = 0
        var rate = 0.0
        var identity = ""
        try {
            automation.serviceInfo = automation.serviceInfo.apply { this.flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS }
            shell("ime disable $pkg/.ime.FumoInputMethodService")
            shell("ime enable $pkg/.ime.FumoInputMethodService")
            shell("ime set $pkg/.ime.FumoInputMethodService")
            val result = shell("am start -W -f 0x10008000 -n $pkg.test/$pkg.PerfEditorActivity --es channel $channel --es receiverPackage ${context.packageName}" +
                if (sentences) " --es initialBase64 cHJlZml4IA== --ei capFlags 16384" else "")
            assertTrue(result, result.contains("Status: ok")); launched = true
            SystemClock.sleep(500)
            shell("input tap 400 400")
            await("Debug keyboard must appear") { bounds("a") != null }
            SystemClock.sleep(700)
            val imePid = shell("pidof $pkg").trim().split(' ').first().toInt()
            assertNotEquals("IME must remain outside instrumentation", android.os.Process.myPid(), imePid)
            identity = "imePid=$imePid driverPid=${android.os.Process.myPid()}"
            assertTrue("Must measure a debuggable APK", shell("dumpsys package $pkg").contains("DEBUGGABLE"))
            val positions = ("actuallykeyboardwarm".map { it.toString() } + "Delete").distinct()
                .associateWith { requireNotNull(bounds(it)) }
            automation = instrumentation.getUiAutomation(UiAutomation.FLAG_DONT_USE_ACCESSIBILITY)
            // Inject directly into InputDispatcher. UiAutomation's overloads
            // synchronize WindowManager surface transactions around every tap,
            // which physical touch input does not do.
            automation.adoptShellPermissionIdentity("android.permission.INJECT_EVENTS")
            val inputManager = context.getSystemService(android.hardware.input.InputManager::class.java)
            val inject = android.hardware.input.InputManager::class.java.getMethod("injectInputEvent",
                InputEvent::class.java, Int::class.javaPrimitiveType)
            fun tap(label: String, beforeUp: () -> Unit = {}) {
                val rect = positions.getValue(label)
                val down = SystemClock.uptimeMillis()
                for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
                    if (action == MotionEvent.ACTION_UP) beforeUp()
                    val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, rect.exactCenterX(), rect.exactCenterY(), 0)
                    event.source = InputDevice.SOURCE_TOUCHSCREEN
                    try { assertEquals(true, inject.invoke(inputManager, event, 0)) } finally { event.recycle() }
                    if (action == MotionEvent.ACTION_DOWN) SystemClock.sleep(10)
                }
            }
            var expected = prefix
            for (label in "warm".map { it.toString() } + List(4) { "Delete" }) {
                expected = if (label == "Delete") expected.dropLast(1) else expected + label
                tap(label)
                await("Warm edit '$label' must arrive (expected '$expected')") { text.get() == expected }
                SystemClock.sleep(80)
            }
            SystemClock.sleep(700)
            shell("dumpsys gfxinfo $pkg reset")
            val rounds = InstrumentationRegistry.getArguments().getString("rounds", "3").toInt()
            val start = SystemClock.uptimeMillis()
            var edits = 0
            repeat(rounds) {
                for (label in "actuallykeyboard".map { it.toString() } + List(16) { "Delete" }) {
                    expected = if (label == "Delete") expected.dropLast(1) else expected + label
                    val edit = Edit(expected, System.nanoTime())
                    pending += edit
                    tap(label) { edit.release.set(System.nanoTime()) }
                    edits++
                    val remaining = start + edits * 100 - SystemClock.uptimeMillis()
                    if (remaining > 0) SystemClock.sleep(remaining)
                }
            }
            requested = edits
            rate = edits * 1000.0 / (SystemClock.uptimeMillis() - start)
            Log.i("FumoExternal", "imePid=$imePid driverPid=${android.os.Process.myPid()} cadence=$rate keys/sec")
            assertTrue("Injection cadence must exceed nine keys/sec", rate >= 9)
            await("Every queued edit must arrive in order") { pending.isEmpty() }
            assertEquals(edits, samples.size); assertEquals(prefix, text.get())
            if (sentences) assertTrue("Sentence capitalization must still be queried", capsQueries.get() > 0)
            else assertEquals("No per-key capitalization IPC is needed without caps flags", 0, capsQueries.get())
            completed = true
            SystemClock.sleep(700)
        } finally {
            if (launched) {
                fun metric(name: String, values: List<Double>): String {
                    if (values.isEmpty()) return "$name n=0"
                    val sorted = values.sorted()
                    return "$name n=${sorted.size} p50=${sorted[sorted.size/2]} p95=${sorted[sorted.size*95/100]} max=${sorted.last()} ms"
                }
                val metrics = "locale=$locale completed=$completed requested=$requested matched=${samples.size} pending=${pending.size} cadence=$rate capsQueries=${capsQueries.get()} $identity\n" +
                    metric("downToEditor", samples) + "\n" + metric("releaseToEditor", releaseSamples) + "\nfinalText=${text.get()}"
                Log.i("FumoExternal", metrics)
                context.cacheDir.resolve("external-input-performance.txt").writeText(metrics + "\n" + shell("dumpsys gfxinfo $pkg framestats"))
                context.cacheDir.resolve("external-input-samples.csv").writeText("edit,downNs,releaseNs,changedNs,text\n" + rows.joinToString("\n"))
            }
            automation.dropShellPermissionIdentity()
            context.unregisterReceiver(receiver)
            if (launched) { shell("input keyevent KEYCODE_BACK"); shell("input keyevent KEYCODE_BACK") }
            if (previousIme.isNotBlank() && previousIme != "null") shell("ime set $previousIme")
            automation = instrumentation.uiAutomation
            automation.serviceInfo = automation.serviceInfo.apply { this.flags = flags }
        }
    }
    /** Continuous real pointer streams exercise the GPU ribbon and multi-contact
     * path; NativeImeEditorInstrumentedTest separately checks decoded words. */
    @Test fun continuousNativeSwipes() {
        org.junit.Assume.assumeTrue(InstrumentationRegistry.getArguments().getString("externalBenchmark")=="true")
        val args=InstrumentationRegistry.getArguments()
        val pointers=args.getString("swipePointers","1").toInt().coerceIn(1,2)
        val locale=args.getString("locale","en-US")
        val swipeWord=args.getString("swipeWord","keyboard")
        require(locale.matches(Regex("[a-z]{2,3}-[A-Z]{2}"))) {"Invalid benchmark locale"}
        require(swipeWord.matches(Regex("[a-z]{2,48}"))) {"Swipe word must contain 2–48 ASCII letters"}
        val context=instrumentation.targetContext;val channel=UUID.randomUUID().toString()
        val updates=AtomicInteger();val text=AtomicReference("")
        val receiver=object:BroadcastReceiver(){override fun onReceive(context:Context?,intent:Intent){
            if(intent.getStringExtra("channel")==channel){updates.incrementAndGet();text.set(intent.getStringExtra("text").orEmpty())}
        }}
        val previousIme=shell("settings get secure default_input_method").trim()
        val flags=automation.serviceInfo.flags
        context.registerReceiver(receiver,android.content.IntentFilter("$pkg.PERF_TEXT"),Context.RECEIVER_EXPORTED)
        var started=0L;var ended=0L;var complete=false
        try {
            automation.serviceInfo=automation.serviceInfo.apply{this.flags=flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS}
            shell("ime set $pkg/.ime.FumoInputMethodService")
            val result=shell("am start -W -f 0x10008000 -n $pkg.test/$pkg.PerfEditorActivity --es channel $channel --es receiverPackage ${context.packageName}")
            assertTrue(result,result.contains("Status: ok"));shell("input tap 400 400")
            await("Native keyboard visible"){bounds("a")!=null};SystemClock.sleep(700)
            val words=listOf(swipeWord,"actually")
            val positions=(words.flatMap{it.map(Char::toString)}+"x").distinct().associateWith{requireNotNull(bounds(it))}
            automation=instrumentation.getUiAutomation(UiAutomation.FLAG_DONT_USE_ACCESSIBILITY)
            automation.adoptShellPermissionIdentity("android.permission.INJECT_EVENTS")
            val manager=context.getSystemService(android.hardware.input.InputManager::class.java)
            val inject=android.hardware.input.InputManager::class.java.getMethod("injectInputEvent",InputEvent::class.java,Int::class.javaPrimitiveType)
            fun position(contact:Int,progress:Float):Pair<Float,Float>{
                val word=words[contact];val segment=(progress*(word.length-1)).coerceIn(0f,(word.length-1).toFloat())
                val a=segment.toInt();val b=(a+1).coerceAtMost(word.lastIndex);val t=segment-a
                val first=positions.getValue(word[a].toString());val last=positions.getValue(word[b].toString())
                return first.exactCenterX()+(last.exactCenterX()-first.exactCenterX())*t to
                    first.exactCenterY()+(last.exactCenterY()-first.exactCenterY())*t
            }
            fun event(down:Long,action:Int,count:Int,progress:Float){
                val properties=Array(count){i->MotionEvent.PointerProperties().apply{id=i;toolType=MotionEvent.TOOL_TYPE_FINGER}}
                val coords=Array(count){i->MotionEvent.PointerCoords().apply{val p=position(i,progress);x=p.first;y=p.second;pressure=1f;size=.05f}}
                val e=MotionEvent.obtain(down,SystemClock.uptimeMillis(),action,count,properties,coords,0,0,1f,1f,0,0,InputDevice.SOURCE_TOUCHSCREEN,0)
                try{assertEquals(true,inject.invoke(manager,e,0))}finally{e.recycle()}
            }
            val rounds=InstrumentationRegistry.getArguments().getString("rounds","3").toInt()
            started=System.nanoTime()
            repeat(rounds){
                val down=SystemClock.uptimeMillis();event(down,MotionEvent.ACTION_DOWN,1,0f)
                if(pointers==2)event(down,MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT),2,0f)
                for(step in 1..120){
                    val wait=down+step*16-SystemClock.uptimeMillis();if(wait>0)SystemClock.sleep(wait)
                    event(down,MotionEvent.ACTION_MOVE,pointers,step/120f)
                }
                if(pointers==2)event(down,MotionEvent.ACTION_POINTER_UP or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT),2,1f)
                event(down,MotionEvent.ACTION_UP,1,1f);SystemClock.sleep(180)
            }
            ended=System.nanoTime()
            await("Swipes must reach real editor"){updates.get()>1}
            if(pointers==1) {
                await("Single-word swipe produces editor text"){text.get().isNotEmpty()}
            } else {
                // Two independent, simultaneous full words stress both GPU
                // ribbons. They are not a valid interleaved single-word input,
                // so no final dictionary match is required. Verify editor
                // responsiveness with a physical key outside the frame window;
                // real overlapping-word correctness has its own native test.
                SystemClock.sleep(350)
                val key=positions.getValue("x");val down=SystemClock.uptimeMillis()
                for(action in listOf(MotionEvent.ACTION_DOWN,MotionEvent.ACTION_UP)) {
                    val e=MotionEvent.obtain(down,SystemClock.uptimeMillis(),action,key.exactCenterX(),key.exactCenterY(),0)
                    e.source=InputDevice.SOURCE_TOUCHSCREEN
                    try{assertEquals(true,inject.invoke(manager,e,2))}finally{e.recycle()}
                }
                await("Editor remains responsive after concurrent trails"){text.get().endsWith("x")}
            }
            complete=true;SystemClock.sleep(500)
        } finally {
            context.cacheDir.resolve("external-input-performance.txt").writeText("completed=$complete workload=SWIPE locale=$locale swipeWord=$swipeWord pointers=$pointers editorUpdates=${updates.get()}\n"+
                "This workload measures frame presentation, not per-key editor latency.\n"+shell("dumpsys gfxinfo $pkg framestats"))
            context.cacheDir.resolve("external-input-samples.csv").writeText("edit,downNs,releaseNs,changedNs,text\n1,$started,$ended,$ended,SWIPE_WINDOW\n")
            automation.dropShellPermissionIdentity();context.unregisterReceiver(receiver)
            shell("input keyevent KEYCODE_BACK");shell("input keyevent KEYCODE_BACK")
            if(previousIme.isNotBlank()&&previousIme!="null")shell("ime set $previousIme")
            automation=instrumentation.uiAutomation;automation.serviceInfo=automation.serviceInfo.apply{this.flags=flags}
        }
    }

}
