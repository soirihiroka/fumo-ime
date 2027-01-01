package org.furrysoftwarefoundation.fumokeyboard

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Bundle
import android.os.Process
import android.os.SystemClock
import android.os.Trace
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.util.Base64
import android.util.Log
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsAnimation
import android.view.WindowManager.LayoutParams
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.CompletionInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import java.util.UUID

private const val NAMESPACE = "org.furrysoftwarefoundation.fumokeyboard"
private const val READY_TIMEOUT_MS = 10_000L

/** An ordinary external editor running in the instrumentation APK's own process. */
class PerfEditorActivity : Activity() {
    private lateinit var editor: EditText
    private val inputMethod get() = requireNotNull(getSystemService(InputMethodManager::class.java))
    private var channel: String? = null
    private var receiverPackage = NAMESPACE
    private var capsQueries = 0
    private var editorActions = 0
    private var lastEditorAction = 0
    private var connections = 0
    private var imeBottom = 0

    private var startupBenchmark = false
    private var startupRequestId = 0L
    private var startupRequestNs = 0L
    private var startupCohort: String? = null
    private var startupShowing = false
    private var startupSettled = false
    private var startupAnimationObserved = false
    private var startupAlive = true
    private var startupEditorReady = false
    private var startupInputTargetReady = false
    private var startupShowDispatched = false
    private val startupInstance = UUID.randomUUID().toString()
    private val startupAnimations = mutableSetOf<WindowInsetsAnimation>()
    private val startupLive get() = startupAlive && !isFinishing && !isDestroyed
    private val startupTargetVisible get() = (imeBottom > 0) == startupShowing
    private val traceName get() = if (startupShowing) "FumoStartupShow" else "FumoStartupHide"

    private fun message(event: String) = Intent("$NAMESPACE.PERF_$event")
        .setPackage(receiverPackage).putExtra("channel", channel)

    private fun startupEvent(event: String, timestampNs: Long = System.nanoTime()) {
        if (!startupBenchmark) return
        sendBroadcast(
            message("STARTUP")
                .putExtra("requestId", startupRequestId)
                .putExtra("cohort", startupCohort).putExtra("event", event)
                .putExtra("timestampNs", timestampNs).putExtra("requestNs", startupRequestNs)
                .putExtra("showing", startupShowing).putExtra("imeBottom", imeBottom)
                .putExtra("editorPid", Process.myPid()).putExtra("activityInstance", startupInstance)
                .putExtra("connections", connections).putExtra("editorFocused", editor.hasFocus())
                .putExtra("windowFocused", editor.hasWindowFocus()).putExtra("attached", editor.isAttachedToWindow)
                .putExtra("inputTargetReady", startupInputTargetReady)
                .putExtra("windowFlags", window.attributes.flags)
                .putExtra("softInputMode", window.attributes.softInputMode)
                .putExtra("animationObserved", startupAnimationObserved)
        )
    }

    private fun awaitStartupEditorReady(deadline: Long) {
        editor.postOnAnimation {
            if (!startupLive || startupEditorReady) return@postOnAnimation
            when {
                editor.isAttachedToWindow && editor.isLaidOut && editor.hasWindowFocus() -> {
                    startupEditorReady = true
                    startupEvent("editor_ready")
                }
                SystemClock.uptimeMillis() < deadline -> awaitStartupEditorReady(deadline)
                else -> startupEvent("editor_ready_timeout")
            }
        }
    }

    private fun awaitStartupInputTarget(request: Long, deadline: Long) {
        editor.postOnAnimation {
            if (!startupLive || request != startupRequestId || !startupShowing || startupShowDispatched) {
                return@postOnAnimation
            }
            if (editor.isAttachedToWindow && editor.isLaidOut && editor.hasWindowFocus() &&
                editor.hasFocus() && connections > 0 && inputMethod.isActive(editor)
            ) {
                startupInputTargetReady = true
                startupEvent("input_target_ready")
                // Dispatch once after Android serves this view. The request clock includes the wait.
                val dispatched = System.nanoTime()
                startupShowDispatched = true
                checkNotNull(window.insetsController).show(WindowInsets.Type.ime())
                startupEvent("show_dispatched", dispatched)
                if (startupTargetVisible) startupFrameFence()
            } else if (SystemClock.uptimeMillis() < deadline) {
                awaitStartupInputTarget(request, deadline)
            } else {
                startupEvent("input_target_timeout")
            }
        }
    }

    private fun settleStartup(event: String) {
        if (startupRequestId == 0L || startupSettled || !startupTargetVisible ||
            (startupShowing && !startupShowDispatched)
        ) return
        startupSettled = true
        Trace.endAsyncSection(traceName, startupRequestId.toInt())
        startupEvent(event)
    }

    private fun startupFrameFence() {
        val request = startupRequestId
        if (request == 0L) return
        editor.postOnAnimation {
            editor.postOnAnimation {
                if (startupLive && request == startupRequestId && startupAnimations.isEmpty() && startupTargetVisible) {
                    settleStartup(if (startupAnimationObserved) "settled_after_animation" else "settled_no_animation")
                }
            }
        }
    }

    private fun requestStartup(show: Boolean, command: Intent) {
        if (!startupBenchmark) return
        if (startupRequestId != 0L && !startupSettled) Trace.endAsyncSection(traceName, startupRequestId.toInt())
        startupRequestId = command.getLongExtra("requestId", 0)
        startupCohort = command.getStringExtra("cohort")
        startupShowing = show
        startupSettled = false
        startupAnimationObserved = false
        startupInputTargetReady = false
        startupShowDispatched = false
        startupRequestNs = System.nanoTime()
        Trace.beginAsyncSection(traceName, startupRequestId.toInt())
        startupEvent("request")
        if (show) {
            val mode = window.attributes.softInputMode and LayoutParams.SOFT_INPUT_MASK_STATE.inv()
            window.setSoftInputMode(mode or LayoutParams.SOFT_INPUT_STATE_UNSPECIFIED)
            window.clearFlags(LayoutParams.FLAG_ALT_FOCUSABLE_IM)
            editor.isFocusableInTouchMode = true
            editor.requestFocus()
            awaitStartupInputTarget(startupRequestId, SystemClock.uptimeMillis() + READY_TIMEOUT_MS)
        } else {
            inputMethod.hideSoftInputFromWindow(editor.windowToken, 0)
            if (startupTargetVisible) startupFrameFence()
        }
    }

    private val controls = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (channel != intent.getStringExtra("channel")) return
            when (intent.getStringExtra("command")) {
                "startup-show" -> requestStartup(true, intent)
                "startup-hide" -> requestStartup(false, intent)
                "startup-finish" -> if (startupBenchmark) {
                    startupAlive = false
                    finish()
                }
                "replace" -> {
                    BaseInputConnection.removeComposingSpans(editor.text)
                    replaceText(intent.getStringExtra("text"))
                    inputMethod.restartInput(editor)
                }
                "selection" -> {
                    val length = editor.length()
                    val start = intent.getIntExtra("start", length).coerceIn(0, length)
                    val end = intent.getIntExtra("end", start).coerceIn(0, length)
                    editor.setSelection(start, end)
                }
                "show" -> {
                    editor.requestFocus()
                    showEditor()
                }
                "mode" -> {
                    val type = intent.getIntExtra("inputType", InputType.TYPE_CLASS_TEXT)
                    // Keep the editor editable even for a hardware-key-only connection.
                    editor.inputType = if (type == InputType.TYPE_NULL) InputType.TYPE_CLASS_TEXT else type
                    editor.setRawInputType(type)
                    editor.imeOptions = intent.getIntExtra("imeOptions", 0)
                    editor.requestFocus()
                    inputMethod.restartInput(editor)
                    showEditor()
                }
                "completions" -> inputMethod.displayCompletions(editor, arrayOf(CompletionInfo(91, 0, "host-choice")))
            }
            reportState(intent.getLongExtra("requestId", 0))
        }
    }

    private fun reportState(requestId: Long) {
        sendBroadcast(
            message("STATE").putExtra("requestId", requestId)
                .putExtra("text", editor.text.toString()).putExtra("selectionStart", editor.selectionStart)
                .putExtra("selectionEnd", editor.selectionEnd).putExtra("inputType", editor.inputType)
                .putExtra("imeBottom", imeBottom).putExtra("actions", editorActions)
                .putExtra("lastAction", lastEditorAction).putExtra("connections", connections)
        )
    }

    private fun showEditor() {
        inputMethod.showSoftInput(editor, InputMethodManager.SHOW_IMPLICIT)
    }

    private fun replaceText(text: CharSequence?) {
        editor.setText(text)
        editor.setSelection(editor.length())
    }

    private inner class TestEditor : EditText(this@PerfEditorActivity) {
        override fun onCreateInputConnection(info: EditorInfo): InputConnection? {
            if (inputType == InputType.TYPE_NULL) {
                info.inputType = InputType.TYPE_NULL
                connections++
                return object : BaseInputConnection(this, false) {
                    override fun sendKeyEvent(event: KeyEvent): Boolean {
                        editor.post { editor.dispatchKeyEvent(event) }
                        return true
                    }
                    override fun commitText(text: CharSequence?, position: Int) = false
                    override fun setComposingText(text: CharSequence?, position: Int) = false
                }
            }
            val original = super.onCreateInputConnection(info) ?: return null
            connections++
            startupEvent("input_connection")
            return object : InputConnectionWrapper(original, false) {
                override fun getCursorCapsMode(modes: Int): Int {
                    capsQueries++
                    return super.getCursorCapsMode(modes)
                }
                override fun commitCompletion(completion: CompletionInfo): Boolean {
                    editor.post { replaceText(completion.text) }
                    return true
                }
            }
        }
    }

    private val watcher = object : TextWatcher {
        override fun beforeTextChanged(s: CharSequence, start: Int, count: Int, after: Int) = Unit
        override fun afterTextChanged(s: Editable) = Unit
        override fun onTextChanged(s: CharSequence, start: Int, before: Int, count: Int) {
            val changed = System.nanoTime()
            sendBroadcast(
                message("TEXT").putExtra("text", s.toString()).putExtra("changed", changed)
                    .putExtra("editorPid", Process.myPid()).putExtra("capsQueries", capsQueries)
            )
        }
    }

    private inner class StartupAnimation : WindowInsetsAnimation.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
        override fun onPrepare(animation: WindowInsetsAnimation) {
            if (animation.typeMask and WindowInsets.Type.ime() != 0) {
                startupAnimations.add(animation)
                startupAnimationObserved = true
                startupEvent("animation_prepare")
            }
        }

        override fun onStart(animation: WindowInsetsAnimation, bounds: WindowInsetsAnimation.Bounds): WindowInsetsAnimation.Bounds {
            if (animation in startupAnimations) startupEvent("animation_start")
            return bounds
        }

        override fun onProgress(insets: WindowInsets, animations: MutableList<WindowInsetsAnimation>): WindowInsets {
            imeBottom = insets.getInsets(WindowInsets.Type.ime()).bottom
            return insets
        }

        override fun onEnd(animation: WindowInsetsAnimation) {
            if (startupAnimations.remove(animation)) {
                startupEvent("animation_end")
                if (startupAnimations.isEmpty()) settleStartup("settled_after_animation")
            }
        }
    }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        startupBenchmark = intent.getBooleanExtra("startupBenchmark", false)
        val state = if (startupBenchmark) LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN else LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE
        window.setSoftInputMode(state or LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        if (startupBenchmark) window.addFlags(LayoutParams.FLAG_ALT_FOCUSABLE_IM)
        channel = intent.getStringExtra("channel")
        receiverPackage = intent.getStringExtra("receiverPackage") ?: NAMESPACE
        editor = TestEditor()
        editor.gravity = Gravity.TOP or Gravity.START
        val defaultType = InputType.TYPE_CLASS_TEXT or intent.getIntExtra("capFlags", 0)
        editor.inputType = intent.getIntExtra("inputType", defaultType)
        editor.imeOptions = intent.getIntExtra("imeOptions", 0)
        editor.contentDescription = "Fumo native test editor"
        editor.setOnEditorActionListener { _, action, _ ->
            editorActions++
            lastEditorAction = action
            reportState(0)
            action != EditorInfo.IME_NULL
        }
        intent.getStringExtra("initialBase64")?.let {
            replaceText(String(Base64.decode(it, Base64.DEFAULT), Charsets.UTF_8))
        }
        editor.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        editor.addTextChangedListener(watcher)
        editor.setOnApplyWindowInsetsListener { _, insets ->
            imeBottom = insets.getInsets(WindowInsets.Type.ime()).bottom
            Log.i("FumoEditorInsets", "imeBottom=$imeBottom")
            if (startupBenchmark && !startupSettled) {
                startupEvent("insets")
                if (startupTargetVisible) startupFrameFence()
            }
            insets
        }
        if (startupBenchmark) editor.setWindowInsetsAnimationCallback(StartupAnimation())
        setContentView(editor)
        registerReceiver(controls, IntentFilter("$NAMESPACE.PERF_CONTROL"), Context.RECEIVER_EXPORTED)
        if (startupBenchmark) {
            editor.isFocusableInTouchMode = false
            editor.clearFocus()
            awaitStartupEditorReady(SystemClock.uptimeMillis() + READY_TIMEOUT_MS)
        } else {
            editor.requestFocus()
        }
    }

    override fun onDestroy() {
        startupAlive = false
        unregisterReceiver(controls)
        super.onDestroy()
    }

    override fun onWindowFocusChanged(focused: Boolean) {
        super.onWindowFocusChanged(focused)
        if (focused && !startupBenchmark) editor.postDelayed({ showEditor() }, 100)
    }
}
