package org.furrysoftwarefoundation.fumokeyboard.bridge

import android.content.Context
import android.database.ContentObserver
import android.graphics.PixelFormat
import android.graphics.Rect
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider
import android.widget.FrameLayout
import java.lang.ref.WeakReference
import java.util.Locale
import kotlin.math.hypot
import kotlin.math.roundToInt
import org.furrysoftwarefoundation.fumokeyboard.core.*
import uniffi.ime_core.EditorKind
import uniffi.ime_core.Action
import uniffi.ime_engine.SharedInputEngine
import uniffi.ime_layout.Alternative
import uniffi.ime_layout.Arrangement
import uniffi.ime_layout.LayoutAction
import uniffi.ime_layout.LayoutRequest
import uniffi.ime_layout.Page
import uniffi.ime_render.*

/** Platform ownership only. Rust owns layout, hit testing, pixels and frame timing. */
open class RustKeyboardView(
    context: Context,
    private var engine: SharedInputEngine? = null,
    private val onAction: (KeyAction) -> Unit = {},
    private val onConfiguration: (ULong) -> Unit = {},
    private val onEditClipboard: (String?) -> Unit = {},
    private val onPopupSelection: () -> Unit = {},
    private val onDesiredHeightChanged: (Int) -> Unit = {},
    private val onInteractionIdle: () -> Unit = {},
    private val canRetireSurface: () -> Boolean = {true},
) : FrameLayout(context), AutoCloseable {
    private val main = Handler.createAsync(Looper.getMainLooper())
    private val plane = SurfaceView(context)
    private var planeReady=false
    private var surface: KeyboardSurface? = null
    private val emojiPickerHandle = lazy { uniffi.ime_render.EmojiPicker() }
    private val emojiPicker by emojiPickerHandle
    private var surfaceEpoch=0L
    private val retiredSurfaces=ArrayDeque<KeyboardSurface>()
    private val retiringInput=SurfaceInputRetirement()
    private val recovery=SurfaceRecovery()
    private var recoveryPosted=false
    private var recoveryActive=false
    private var nativeLibraryReady=false
    private var lastSurfaceError:String?=null
    private val recoverSurface=Runnable {
        recoveryPosted=false
        if(!closed&&isAttachedToWindow&&isShown&&plane.holder.surface.isValid&&surface==null) {
            surfaceGeneration++
            attach(plane.holder)
            surface?.requestRedraw(surfaceGeneration.toULong())
        }
    }
    private var closed = false
    private val inputActivity = InputActivityFence()
    val inputIdle: Boolean get() = inputActivity.idle
    fun nativeModalActive(): Boolean = surface?.modalActive() == true
    private var state = KeyboardUiState(KeyboardProfile())
    private var session = 0UL
    private var generation = 0L
    private var palette: Palette? = null
    private var mode = SurfaceMode.KEYBOARD
    private var configured: SurfaceConfiguration? = null
    private var content: SurfaceContent? = null
    private var configuredWidth = -1f
    private var nativeHeight = 0
    private var navigationBottom = 0f
    private var statusTop = 0f
    private var document:Document?=null
    // Surface.getGenerationId is hidden Android API; this public-API lifecycle
    // epoch identifies the current native buffer queue without reflection.
    private var surfaceGeneration=0
    private var attachedNative:Pair<ULong,Int>?=null
    private var presentedGeneration:Int?=null
    private var heldDeleteEpoch:Long?=null
    private val pendingRedraws=ArrayDeque<Pair<Int,Runnable>>()
    private var nodes: List<SemanticNode>? = null
    private var focused = View.NO_ID
    private var hovered = View.NO_ID
    private var inlineHost: View? = null
    private var modalBackDispatcher:android.window.OnBackInvokedDispatcher?=null
    private val modalBackCallback=object:android.window.OnBackAnimationCallback {
        override fun onBackStarted(event:android.window.BackEvent){surface?.modalBackProgress(0f)}
        override fun onBackProgressed(event:android.window.BackEvent){surface?.modalBackProgress(event.progress)}
        override fun onBackCancelled(){surface?.cancelModalBack()}
        override fun onBackInvoked(){dismissNativeModal();syncModalBack()}
    }
    private var inlineCovered=false
    private var inlineVisibility=VISIBLE
    private var inlineImportance=IMPORTANT_FOR_ACCESSIBILITY_AUTO
    private val animatorObserver = object : ContentObserver(main) {
        override fun onChange(selfChange: Boolean) { refresh() }
    }
    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        contentDescription = context.getString(R.string.native_fumo_keyboard)
        plane.holder.setFormat(PixelFormat.TRANSLUCENT)
        plane.setSurfaceLifecycle(SurfaceView.SURFACE_LIFECYCLE_FOLLOWS_ATTACHMENT)
        plane.setZOrderMediaOverlay(true)
        plane.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        addView(plane, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT, android.view.Gravity.BOTTOM))
        plane.holder.addCallback(object : SurfaceHolder.Callback2 {
            override fun surfaceCreated(holder:SurfaceHolder) { finishRedraws();surfaceGeneration++;android.util.Log.d("FumoSurface","created ${debugSurfaceState()}");attach(holder) }
            override fun surfaceChanged(holder:SurfaceHolder,format:Int,width:Int,height:Int) { finishRedraws();surfaceGeneration++;android.util.Log.d("FumoSurface","changed ${width}x$height ${debugSurfaceState()}");attach(holder) }
            override fun surfaceDestroyed(holder:SurfaceHolder) {
                android.util.Log.d("FumoSurface","destroyed ${debugSurfaceState()}");finishRedraws()
                surfaceGeneration++;attachedNative=null;presentedGeneration=null
                surface?.let { nativeDetach(it.nativeToken().toLong()) }
            }
            override fun surfaceRedrawNeeded(holder:SurfaceHolder) { surface?.requestRedraw(surfaceGeneration.toULong()) }
            override fun surfaceRedrawNeededAsync(holder:SurfaceHolder,drawingFinished:Runnable) {
                if(closed||!holder.surface.isValid||!isShown||windowVisibility!=VISIBLE) {drawingFinished.run();return}
                pendingRedraws.addLast(surfaceGeneration to drawingFinished)
                android.util.Log.d("FumoSurface","redraw requested ${debugSurfaceState()}")
                if(surface==null)attach(holder)
                surface?.requestRedraw(surfaceGeneration.toULong()) ?: finishRedraws()
            }
        })
        plane.setOnTouchListener { _, event -> if(mode==SurfaceMode.LAYOUT_PREVIEW)false else surface?.let { nativeTouch(it.nativeToken().toLong(), event) } ?: false }
        setOnApplyWindowInsetsListener { _, insets ->
            val bottom = insets.getInsets(android.view.WindowInsets.Type.navigationBars()).bottom.toFloat()
            val top=insets.getInsets(android.view.WindowInsets.Type.statusBars() or android.view.WindowInsets.Type.displayCutout()).top.toFloat()
            if (bottom != navigationBottom || top!=statusTop) { navigationBottom = bottom;statusTop=top; refresh() }
            insets
        }
        planeReady=true
    }
    fun render(value: KeyboardUiState, inputSession: ULong = session, editorGeneration: Long = generation,
        colors: Palette? = palette, surfaceMode: SurfaceMode = mode) {
        // Composition, candidates and hit priors travel directly between Rust
        // engine and scene. They must not wake the Android presentation layer.
        val platform=value.copy(composition=Composition(),candidates=emptyList(),nextKeyProbabilities=emptyMap())
        if(state==platform && session==inputSession && generation==editorGeneration && palette==colors && mode==surfaceMode) return
        state = platform; session = inputSession; generation = editorGeneration; palette = colors; mode = surfaceMode
        refresh()
    }
    fun attachDocument(value:Document) {document=value;surface?.attachDocument(value)}
    fun debugSurfaceState():String {
        val origin=IntArray(2);getLocationOnScreen(origin)
        return "attached=$isAttachedToWindow shown=$isShown visibility=$visibility windowVisibility=$windowVisibility planeWindowVisibility=${plane.windowVisibility} planeShown=${plane.isShown} size=${width}x$height desired=${surface?.desiredHeight()} origin=${origin[0]},${origin[1]} overlay=${expandedOverlayInset()} holder=${plane.holder.surface.isValid} generation=${surfaceGeneration} token=${surface?.nativeToken()} pending=${pendingRedraws.size} presented=$presentedGeneration closed=$closed"
    }
    private fun finishRedraws(generation:Int?=null) {
        val current=surfaceGeneration
        val remaining=ArrayDeque<Pair<Int,Runnable>>()
        while(pendingRedraws.isNotEmpty()) {
            val (requested,done)=pendingRedraws.removeFirst()
            if(generation==null || (requested==generation&&requested==current)) {
                android.util.Log.d("FumoSurface","redraw finished generation=$requested current=$current")
                try {done.run()} catch(failure:RuntimeException) {android.util.Log.w("FumoSurface","Retired redraw completion failed",failure)}
            } else remaining.addLast(requested to done)
        }
        pendingRedraws.addAll(remaining)
    }
    fun attachEngine(value:SharedInputEngine) {
        if(closed)return
        engine=value
        try {surface?.attachEngine(value)} catch(failure:Exception){surfaceFailed("engine attachment",failure)}
    }
    fun geometryConfiguration(editorGeneration:Long):ULong?=surface?.geometryConfiguration(editorGeneration)
    fun setContextPredictions(editorGeneration:Long,candidates:List<Candidate>) {
        surface?.contextPredictions(editorGeneration,candidates.map { uniffi.ime_core.Candidate(it.id,it.text,it.reading,it.isCorrection,it.annotation) })
    }
    fun showLanguagePicker() { surface?.showLanguagePicker() }
    fun pause() {
        recoveryActive=false
        main.removeCallbacks(recoverSurface);recoveryPosted=false
        inputActivity.resetPointers();unregisterModalBack();surface?.pause()
    }
    private fun activateRecovery() {
        if(!recoveryActive&&isAttachedToWindow&&isShown&&windowVisibility==VISIBLE){recoveryActive=true;recovery.activated()}
    }
    private fun relayPlaneVisibility() {
        if(!planeReady||closed)return
        main.post {
            if(!closed&&isAttachedToWindow&&windowVisibility==VISIBLE&&isShown) {
                // Repair a SurfaceView child that missed the IME window's
                // visibility relay while its InputMethodService reattached.
                plane.dispatchWindowVisibilityChanged(VISIBLE)
                inlineHost?.dispatchWindowVisibilityChanged(VISIBLE)
                android.util.Log.d("FumoSurface","visibility relayed ${debugSurfaceState()}")
            }
        }
    }
    fun resume() {
        if(closed||!planeReady)return
        if(!isAttachedToWindow||!isShown||windowVisibility!=VISIBLE){pause();return}
        activateRecovery()
        refresh()
        surface?.resume();relayPlaneVisibility()
    }
    fun setInlineSuggestions(view: View?) {
        inlineHost?.let {
            if(inlineCovered){it.visibility=inlineVisibility;it.importantForAccessibility=inlineImportance}
            removeView(it)
        };inlineCovered=false;inlineHost = view
        view?.let { (it.parent as? ViewGroup)?.removeView(it);addView(it,LayoutParams(LayoutParams.MATCH_PARENT,(48*resources.displayMetrics.density).roundToInt()).apply {
            topMargin=(64*resources.displayMetrics.density).roundToInt()
        }) }
        nodes=null;refresh();relayPlaneVisibility()
        if((context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager).isEnabled)
            notifyNativeContentChanged()
    }
    private fun attach(holder: SurfaceHolder) {
        if(closed||!isAttachedToWindow||!holder.surface.isValid)return
        try {
            refresh()
            surface?.let { attachNativeIfReady(it);if(isShown&&windowVisibility==VISIBLE)it.resume()else it.pause() }
        }catch(failure:Exception){surfaceFailed("surface attachment",failure)}
    }
    protected open fun attachNativeSurface(token:ULong,value:Surface):Boolean = nativeAttach(token.toLong(),value)
    private fun attachNativeIfReady(current:KeyboardSurface) {
        if(!plane.holder.surface.isValid||!isShown||windowVisibility!=VISIBLE)return
        val identity=current.nativeToken() to surfaceGeneration
        if(attachedNative==identity)return
        if(!attachNativeSurface(identity.first,plane.holder.surface))throw SurfaceException.Rendering("Android native window acquisition failed")
        attachedNative=identity;presentedGeneration=null
        current.requestRedraw(surfaceGeneration.toULong())
    }
    private var stringsKey: Pair<String, Int>? = null
    private var stringsCache: Map<String, String> = emptyMap()
    private fun nativeStrings(): Map<String, String> {
        val key = resources.configuration.locales.toLanguageTags() to state.images.size
        if (stringsKey != key) {
            stringsCache = localizedNativeStrings(resources, state.images.size)
            stringsKey = key
        }
        return stringsCache
    }
    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        contentDescription = context.getString(R.string.native_fumo_keyboard)
        nodes = null
        refresh()
        notifyNativeContentChanged()
    }
    private fun configuration(): SurfaceConfiguration {
        val metrics = resources.displayMetrics;val c = resources.configuration
        val maximum=context.getSystemService(android.view.WindowManager::class.java).maximumWindowMetrics
        val stableStatus=maximum.windowInsets.getInsetsIgnoringVisibility(android.view.WindowInsets.Type.statusBars() or android.view.WindowInsets.Type.displayCutout()).top.toFloat()
        val profile = state.profile;val colors = palette ?: systemPalette(context,state.darkTheme)
        val trail = when(state.swipeTrailColor) { SwipeTrailColor.BLUE -> 0xff80bfffU;SwipeTrailColor.PINK -> 0xffffa1d4U
            SwipeTrailColor.TEAL -> 0xff78ddc6U;else -> colors.primary }
        val keys = state.keyboardKeys
        val options = KeyOptions(
            keys.numberRow, keys.passwordNumberRow, UtilityKey.valueOf(keys.shortcut.name),
            keys.comma, keys.period, keys.emojiRow, keys.symbolsEmojiRow, keys.emojiScale,
            state.personalizedEmoji
        )
        val style=SurfaceStyle(colors,metrics.density,c.fontScale,c.screenWidthDp.toUInt(),c.screenHeightDp.toUInt(),
            c.smallestScreenWidthDp.toUInt(),if(mode==SurfaceMode.CLIPBOARD_EDITOR || mode==SurfaceMode.MEDIA_LIBRARY) height.toFloat() else maximum.bounds.height().toFloat(),maximum.bounds.top.toFloat(),if(mode==SurfaceMode.KEYBOARD) stableStatus else statusTop,hypot(metrics.widthPixels/metrics.xdpi.coerceAtLeast(1f),metrics.heightPixels/metrics.ydpi.coerceAtLeast(1f)),
            navigationBottom,if(inlineHost==null) 0f else 48*metrics.density,state.heightScale,state.heightRevision,Settings.Global.getFloat(context.contentResolver,Settings.Global.ANIMATOR_DURATION_SCALE,1f),
            mode,Effect.valueOf(state.keyEffectStyle.name),state.keyPreview,state.swipeTyping,state.split,
            uniffi.ime_render.TabletLayout.valueOf(state.tabletLayoutMode.name),uniffi.ime_render.OneHanded.valueOf(state.oneHandedMode.name),state.showHitTestBorders,
            state.shiftMode.ordinal.toUInt(),state.enterKey.name,state.actionLabel,state.languageLabel,state.language.name,
            trail,colors.secondary,state.swipeTrailThickness,state.swipeTrailTaper,state.swipeTrailHead,state.swipeTrailGlow,c.locales[0].toLanguageTag(),options,nativeStrings())
        return SurfaceConfiguration(session,generation,state.activeKeyboardId,LayoutRequest(Locale.forLanguageTag(profile.locale.replace('_','-')),
            when(profile.arrangement.lowercase()) { "dvorak"->Arrangement.DVORAK;"gojuon"->Arrangement.GOJUON;"kana12"->Arrangement.KANA12
                "godan"->Arrangement.GODAN;"kana_jis","kanajis"->Arrangement.KANA_JIS;"pinyin9"->Arrangement.PINYIN9
                "zhuyin"->Arrangement.ZHUYIN;"zhuyin9"->Arrangement.ZHUYIN9;"shuangpin"->Arrangement.SHUANGPIN
                "cangjie"->Arrangement.CANGJIE;"quick"->Arrangement.QUICK;"stroke"->Arrangement.STROKE;"q9"->Arrangement.Q9;"wubi"->Arrangement.WUBI
                "azerty"->Arrangement.AZERTY;"qwertz"->Arrangement.QWERTZ;"cyrillic"->Arrangement.CYRILLIC;"dubeolsik"->Arrangement.DUBEOLSIK;else->Arrangement.QWERTY },
            Page.valueOf(profile.page),profile.uppercase,when(profile.editorMode.lowercase()) { "raw"->EditorKind.RAW;"password"->EditorKind.PASSWORD
                "email"->EditorKind.EMAIL;"url"->EditorKind.URL;"number"->EditorKind.NUMBER;"phone"->EditorKind.PHONE
                "datetime"->EditorKind.DATE_TIME;else->EditorKind.TEXT }),
            state.languages.map { Alternative(it.label+if(it.detail.isBlank()) "" else "\n${it.detail}",LayoutAction.SelectLanguage(it.id)) },style)
    }
    private fun platformContent()=SurfaceContent(
        if(state.showEmoji) Panel.EMOJI else when(state.panel) { KeyboardPanel.MENU->Panel.TOOLS;KeyboardPanel.CLIPBOARD->Panel.CLIPBOARD
            KeyboardPanel.MEDIA->Panel.MEDIA;KeyboardPanel.RESIZE->Panel.RESIZE;else->Panel.KEYS },state.privateMode,
        state.recording,state.transcribing,state.recordingLevel,state.recordingMessage,
        state.clipboardEntries.map { SurfaceClipboard(it.id,it.text,it.createdAt.coerceAtLeast(0).toULong(),it.pinned) },state.clipboardEnabled,
        state.images.map { SurfaceImage(it.id,it.path,it.mimeType) },supportsImages(state.imageMimeTypes),state.mediaMessage)
    protected open fun createNativeSurface(configuration:SurfaceConfiguration,width:Float,listener:SurfaceListener):KeyboardSurface =
        KeyboardSurface(configuration,width,listener,engine,emojiPicker)

    private fun refresh() {
        if(closed || !isAttachedToWindow) return
        activateRecovery()
        if(surface==null&&(!isShown||windowVisibility!=VISIBLE||recoveryPosted||!recovery.canAttempt()))return
        try { refreshNative() }
        catch(failure:Exception){surfaceFailed("surface initialization/configuration",failure)}
        catch(failure:LinkageError){surfaceFailed("native library initialization",failure)}
    }
    private fun refreshNative() {
        if(!nativeLibraryReady) {
            android.os.Trace.beginSection("FumoRenderLibrary")
            try { System.loadLibrary("ime_render");uniffi.ime_render.uniffiEnsureInitialized();nativeLibraryReady=true }
            finally { android.os.Trace.endSection() }
        }
        val width=(if(width>0) width else resources.displayMetrics.widthPixels).toFloat()
        val next=configuration()
        var current=surface
        if(current==null) {
            android.os.Trace.beginSection("FumoSurfaceCreate")
            try { current=createNativeSurface(next,width,Listener(this,++surfaceEpoch)) } finally { android.os.Trace.endSection() }
            surface=current;configured=next;configuredWidth=width
            document?.let(current::attachDocument)
        } else if(next!=configured || width!=configuredWidth) {
            current.configure(next,width);configured=next;configuredWidth=width
        }
        val update=platformContent()
        if(update!=content) { current.update(update);content=update }
        checkHeight()
        attachNativeIfReady(current)
    }
    private fun nativeVerticalOffset():Int=if(mode==SurfaceMode.KEYBOARD)height-(surface?.desiredHeight()?.toInt()?:height)else 0
    fun localInput(action:KeyAction):Boolean = surface?.localInput(action.toEngine()) ?: false
    fun expandedOverlayInset():Int=surface?.overlayInset()?.toInt()?:0
    fun baseKeyboardHeight():Int=surface?.let {it.desiredHeight().toInt()-it.overlayInset().toInt()}?:nativeHeight
    fun dismissNativeModal():Boolean=surface?.dismissModal()?.also {if(it)checkHeight()}?:false
    private fun unregisterModalBack(){modalBackDispatcher?.unregisterOnBackInvokedCallback(modalBackCallback);modalBackDispatcher=null}
    private fun syncModalBack(){
        val dispatcher=if(!closed&&isAttachedToWindow&&isShown&&surface?.backModalActive()==true)findOnBackInvokedDispatcher()else null
        if(dispatcher===modalBackDispatcher)return
        unregisterModalBack()
        dispatcher?.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_OVERLAY,modalBackCallback)
        modalBackDispatcher=dispatcher
    }
    private fun checkHeight() {
        syncModalBack()
        val height=surface?.desiredHeight()?.toInt() ?: return
        if(height<=0)return // A retiring failed scene cannot collapse the IME.
        if(height!=nativeHeight) { nativeHeight=height;requestLayout();onDesiredHeightChanged(height) }
        inlineHost?.let { view ->
            val covered=surface?.modalActive()==true
            if(covered&&!inlineCovered){
                inlineVisibility=view.visibility;inlineImportance=view.importantForAccessibility;inlineCovered=true
                view.visibility=INVISIBLE;view.importantForAccessibility=IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            }else if(!covered&&inlineCovered){
                view.visibility=inlineVisibility;view.importantForAccessibility=inlineImportance;inlineCovered=false
            }
            val top=(surface?.inlineSlotTop()?.toInt() ?: 0)+nativeVerticalOffset()
            val params=view.layoutParams as LayoutParams
            if(params.topMargin!=top) {params.topMargin=top;view.layoutParams=params}
        }
    }
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        context.contentResolver.registerContentObserver(Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE),false,animatorObserver)
        refresh();requestApplyInsets();relayPlaneVisibility()
    }
    override fun onDetachedFromWindow() {
        context.contentResolver.unregisterContentObserver(animatorObserver)
        recoveryActive=false;main.removeCallbacks(recoverSurface);recoveryPosted=false
        disposeSurface();super.onDetachedFromWindow()
    }
    override fun onSizeChanged(w:Int,h:Int,oldw:Int,oldh:Int) {
        super.onSizeChanged(w,h,oldw,oldh)
        if(w!=oldw || ((mode==SurfaceMode.CLIPBOARD_EDITOR || mode==SurfaceMode.MEDIA_LIBRARY)&&h!=oldh)) refresh()
        else if(h!=oldh)checkHeight()
        if(w!=oldw||h!=oldh)post {
            if(!closed){nodes=null
                if((context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager).isEnabled)notifyNativeContentChanged()
            }
        }
    }
    override fun onMeasure(widthMeasureSpec:Int,heightMeasureSpec:Int) {
        val desired=if(nativeHeight>0) nativeHeight else (402*resources.displayMetrics.density).roundToInt()
        val h=resolveSize(desired,heightMeasureSpec);val w=resolveSize(resources.displayMetrics.widthPixels,widthMeasureSpec)
        super.onMeasure(MeasureSpec.makeMeasureSpec(w,MeasureSpec.EXACTLY),MeasureSpec.makeMeasureSpec(h,MeasureSpec.EXACTLY))
        // Resizing the SurfaceView's buffer queue on every picker transition
        // briefly displays the old buffer at the new top edge. Only the host
        // window needs to resize. Rust clears unused pixels above the keys.
        if (mode == SurfaceMode.KEYBOARD) {
            val buffer = surface?.bufferHeight()?.toInt() ?: h
            if (buffer > h) plane.measure(
                MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(buffer, MeasureSpec.EXACTLY),
            )
        }
    }
    override fun onVisibilityAggregated(isVisible:Boolean) {
        super.onVisibilityAggregated(isVisible)
        if(!planeReady||closed)return
        if(isVisible)resume()else pause()
    }
    override fun onWindowVisibilityChanged(visibility:Int) {
        super.onWindowVisibilityChanged(visibility)
        if(!planeReady||closed)return
        if(visibility!=VISIBLE) {plane.dispatchWindowVisibilityChanged(visibility);inlineHost?.dispatchWindowVisibilityChanged(visibility)}
        else relayPlaneVisibility()
        if(visibility==VISIBLE)resume()else pause()
    }
    private fun disposeSurface(retire:Boolean=false) {
        unregisterModalBack()
        finishRedraws()
        val previous=surface
        surface=null;attachedNative=null;presentedGeneration=null;configured=null;content=null;nodes=null;semanticCache=null
        if(heldDeleteEpoch!=null) {
            heldDeleteEpoch=null
            runCatching {onAction(KeyAction.DeleteHeld(false))}.onFailure {android.util.Log.e("FumoInput","Held delete cancellation failed",it)}
        }
        previous?.let {
            try {it.shutdown()}catch(failure:Exception){android.util.Log.e("FumoSkia","Native surface shutdown failed",failure)}
            if(retire)retiredSurfaces.addLast(it) else closeNativeSurface(it)
        }
    }
    private fun closeNativeSurface(value:KeyboardSurface) {
        try {value.close()}catch(failure:Exception){android.util.Log.e("FumoSkia","Native surface release failed",failure)}
    }
    fun releaseRetiredSurfaces() {
        // Scene drop frees unconsumed native action tokens. Keep a failed
        // surface alive until already-posted callbacks AND editor jobs consume
        // them; completed taps must survive a renderer replacement.
        if(!inputActivity.idle)return
        retiringInput.cancellations().forEach {onAction(KeyAction.CancelSwipe(it))}
        if(!canRetireSurface())return
        while(retiredSurfaces.isNotEmpty())closeNativeSurface(retiredSurfaces.removeFirst())
        retiringInput.retired()
    }
    private fun surfaceFailed(phase:String,failure:Throwable) {
        KeyboardDiagnostics.record(context,phase,failure)
        android.util.Log.e("FumoSkia","Native UI failed during $phase",failure)
        surfaceFailed("$phase: ${failure.javaClass.simpleName}: ${failure.message.orEmpty()}")
    }
    private fun surfaceFailed(reason:String) {
        android.util.Log.e("FumoSkia","Renderer epoch=$surfaceEpoch failed: $reason")
        lastSurfaceError=reason
        retiringInput.failed(surfaceEpoch)
        // A failed scene cannot generate its normal pointer CANCEL events.
        // Retain finished work, but cancel contacts whose physical owner ended.
        disposeSurface(retire=true)
        if(closed||recoveryPosted||!isAttachedToWindow||!isShown)return
        val delay=recovery.failed()?:return
        recoveryPosted=true
        main.postDelayed(recoverSurface,delay)
    }
    override fun close() { closed=true;main.removeCallbacks(recoverSurface);recoveryPosted=false;inputActivity.resetPointers();disposeSurface()
        while(retiredSurfaces.isNotEmpty())closeNativeSurface(retiredSurfaces.removeFirst());if(emojiPickerHandle.isInitialized())emojiPicker.close() }
    private fun notifyNativeContentChanged() {
        // Unchecked dispatch requires this check on the main thread. The
        // configuration-change path also runs when accessibility is disabled.
        if(!context.getSystemService(AccessibilityManager::class.java).isEnabled)return
        // Native controls reuse stable virtual IDs. A host-only refresh keeps
        // Android's cached labels/bounds stale across shift, menus and search.
        sendAccessibilityEventUnchecked(AccessibilityEvent.obtain(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED).apply {
            contentChangeTypes=AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE
        })
    }
    private fun semanticsChanged() {
        nodes=null;checkHeight()
        if((context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager).isEnabled) {
            notifyNativeContentChanged()
        }
    }
    private var semanticCache:uniffi.ime_render.SemanticSnapshot?=null
    private fun semanticSnapshot():uniffi.ime_render.SemanticSnapshot? {
        val current=surface?:return null
        val version=current.semanticVersion()
        return semanticCache?.takeIf {nodes!=null&&it.version==version}
            ?:current.semanticSnapshot().also {semanticCache=it;nodes=it.nodes}
    }
    private fun nodeList():List<SemanticNode> = semanticSnapshot()?.nodes.orEmpty()
    private fun virtualEvent(id:Int,type:Int) {
        if(!(context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager).isEnabled)return
        val event=AccessibilityEvent.obtain(type);event.packageName=context.packageName;event.className="android.inputmethodservice.KeyboardView"
        event.setSource(this,id);nodeList().find {it.id.toInt()==id}?.let {event.contentDescription=it.label}
        parent?.requestSendAccessibilityEvent(this,event)
    }
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        val pointer = event.getPointerId(event.actionIndex)
        if (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_POINTER_DOWN)
            inputActivity.down(pointer, action == MotionEvent.ACTION_DOWN)
        return try { super.dispatchTouchEvent(event) } finally {
            val fence = when (action) {
                MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> inputActivity.up(pointer)
                MotionEvent.ACTION_CANCEL -> inputActivity.cancel()
                else -> null
            }
            if (fence != null) main.post {
                // JNI delivered every final notification before dispatch returned;
                // their posted main callbacks precede this marker. A new DOWN
                // invalidates it rather than letting activation cut a new contact.
                if (!closed && inputActivity.delivered(fence)) {retiringInput.pointersReleased();releaseRetiredSurfaces();onInteractionIdle()}
            }
        }
    }
    override fun dispatchHoverEvent(event:MotionEvent):Boolean {
        inlineHost?.takeIf {it.visibility==VISIBLE&&event.x>=it.left&&event.x<it.right&&event.y>=it.top&&event.y<it.bottom}?.let {
            return super.dispatchHoverEvent(event)
        }

        val manager=context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager
        if(!manager.isTouchExplorationEnabled) return super.dispatchHoverEvent(event)
        val snapshot=semanticSnapshot()?:return false
        val logicalY=event.y-if(mode==SurfaceMode.KEYBOARD)(height-snapshot.height.toInt())else 0
        val target=if(event.actionMasked==MotionEvent.ACTION_HOVER_EXIT) View.NO_ID else snapshot.nodes.lastOrNull {
            event.x>=it.left&&event.x<it.right&&logicalY>=it.top&&logicalY<it.bottom }?.id?.toInt() ?: View.NO_ID
        if(target!=hovered) {if(hovered!=View.NO_ID)virtualEvent(hovered,AccessibilityEvent.TYPE_VIEW_HOVER_EXIT)
            hovered=target;if(target!=View.NO_ID)virtualEvent(target,AccessibilityEvent.TYPE_VIEW_HOVER_ENTER)}
        return true
    }
    private val provider=object:AccessibilityNodeProvider() {
        override fun createAccessibilityNodeInfo(id:Int):AccessibilityNodeInfo? {
            if(id==View.NO_ID) return AccessibilityNodeInfo.obtain(this@RustKeyboardView).apply {
                this@RustKeyboardView.onInitializeAccessibilityNodeInfo(this)
                className="android.inputmethodservice.KeyboardView"
                inlineHost?.takeIf {it.visibility==VISIBLE}?.let {addChild(it)}
                val children=nodeList()
                children.forEach {addChild(this@RustKeyboardView,it.id.toInt())}
                if(children.any {it.id==1001u && it.label==context.getString(R.string.native_collapse_suggestions)})addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_COLLAPSE)
                else if(children.any {it.id in 2000U..2199U})addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_EXPAND)
                if(android.util.Log.isLoggable("FumoA11y",android.util.Log.DEBUG)) {
                    val screen=Rect();getBoundsInScreen(screen)
                    val natural=IntArray(2);this@RustKeyboardView.getLocationOnScreen(natural)
                    android.util.Log.d("FumoA11y","host nodeScreen=$screen natural=${natural.joinToString()} size=${this@RustKeyboardView.width}x${this@RustKeyboardView.height}")
                }
            }
            val snapshot=semanticSnapshot()?:return null
            val node=snapshot.nodes.find {it.id.toInt()==id} ?: return null
            return AccessibilityNodeInfo.obtain().apply {
                packageName=context.packageName;className=if(id==90000)"android.widget.EditText" else "android.widget.Button";setSource(this@RustKeyboardView,id)
                if(id==90000) {
                    isEditable=true;isMultiLine=true;document?.selection()?.let {setTextSelection(it.selectionStart.toInt(),it.selectionEnd.toInt())}
                    addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT)
                    addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_SELECTION)
                    addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_COPY)
                    addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CUT)
                    addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_PASTE)
                }
                setParent(this@RustKeyboardView);contentDescription=node.label;text=node.text;stateDescription=node.state
                isEnabled=node.enabled;isSelected=node.selected;isClickable=node.enabled;isFocusable=true;isVisibleToUser=isShown
                isAccessibilityFocused=focused==id;isScrollable=node.scrollable;isLongClickable=node.hasLongClick
                val r=Rect(node.left.toInt(),node.top.toInt(),node.right.toInt(),node.bottom.toInt())
                // Android applies the accessibility window's screen transform
                // separately. Also expose the unscaled coordinates in the host
                // window, including the bottom offset while the IME resizes.
                val local = Rect(r)
                if (mode == SurfaceMode.KEYBOARD) local.offset(0, height - snapshot.height.toInt())
                setBoundsInParent(local)
                val location = IntArray(2)
                getLocationInWindow(location)
                setBoundsInWindow(Rect(local).apply { offset(location[0], location[1]) })
                getLocationOnScreen(location)
                if (mode == SurfaceMode.KEYBOARD) {
                    location[1] = context.getSystemService(android.view.WindowManager::class.java)
                        .maximumWindowMetrics.bounds.bottom - snapshot.height.toInt()
                }
                r.offset(location[0],location[1]);setBoundsInScreen(r)
                if((id==1||id==15)&&android.util.Log.isLoggable("FumoA11y",android.util.Log.DEBUG)) {
                    val natural=IntArray(2);getLocationOnScreen(natural)
                    val inWindow=IntArray(2);getLocationInWindow(inWindow)
                    val parentBounds=Rect();getBoundsInParent(parentBounds)
                    android.util.Log.d("FumoA11y","node=$id native=${node.left},${node.top},${node.right},${node.bottom} snapshotHeight=${snapshot.height} version=${snapshot.version} hostHeight=$height natural=${natural.joinToString()} inWindow=${inWindow.joinToString()} screen=$r parent=$parentBounds")
                }
                addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK)
                addAction(if(focused==id) AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS else AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS)
                if(node.hasLongClick)addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_LONG_CLICK)
                if(node.scrollable) {addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD);addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)}
            }
        }
        override fun performAction(id:Int,action:Int,args:Bundle?):Boolean {
            if(id==View.NO_ID&&(action==AccessibilityNodeInfo.ACTION_EXPAND||action==AccessibilityNodeInfo.ACTION_COLLAPSE))
                return surface?.accessibilityAction(UInt.MAX_VALUE,action.toUInt())?:false
            when(action) {
                AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS->{focused=id;virtualEvent(id,AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED);return true}
                AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS->{focused=View.NO_ID;virtualEvent(id,AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);return true}
            }
            if(id==90000) document?.let {doc->
                when(action) {
                    AccessibilityNodeInfo.ACTION_SET_TEXT->{doc.selectAll();doc.replaceSelection(args?.getCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE)?.toString().orEmpty());return true}
                    AccessibilityNodeInfo.ACTION_SET_SELECTION->{doc.setSelection(args?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT)?:0,args?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT)?:0);return true}
                    AccessibilityNodeInfo.ACTION_COPY,AccessibilityNodeInfo.ACTION_CUT->{
                        val selected=doc.selectedText();if(selected.isNotEmpty())(context.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager).setPrimaryClip(android.content.ClipData.newPlainText(context.getString(R.string.native_clip_text),selected))
                        if(action==AccessibilityNodeInfo.ACTION_CUT)doc.replaceSelection("");return true
                    }
                    AccessibilityNodeInfo.ACTION_PASTE->{val clipboard=context.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                        clipboard.primaryClip?.getItemAt(0)?.coerceToText(context)?.toString()?.let(doc::replaceSelection);return true}
                }
            }
            return surface?.accessibilityAction(id.toUInt(),action.toUInt()) ?: false
        }
        override fun findAccessibilityNodeInfosByText(text:String,id:Int):List<AccessibilityNodeInfo> = nodeList().filter {
            it.label.contains(text,true)||it.text.contains(text,true) }.mapNotNull {createAccessibilityNodeInfo(it.id.toInt())}
    }
    override fun getAccessibilityNodeProvider():AccessibilityNodeProvider=provider
    private class Listener(view:RustKeyboardView,private val epoch:Long):SurfaceListener {
        private val weak=WeakReference(view)
        private fun deliver(editorInput:Boolean=false,block:(RustKeyboardView)->Unit) {weak.get()?.let {view->
            view.inputActivity.callbackPosted()
            view.main.post {
                try {if(!view.closed&&(editorInput||view.surfaceEpoch==epoch&&view.surface!=null))block(view)}
                catch(failure:Exception){
                    if(!view.closed&&view.surfaceEpoch==epoch)view.surfaceFailed("native callback",failure)
                    else android.util.Log.e("FumoInput","Retired native callback failed",failure)
                } finally {
                    if(view.inputActivity.callbackFinished()&&!view.closed){view.releaseRetiredSurfaces();view.onInteractionIdle()}
                }
            }
        }}
        override fun layoutAction(action:LayoutAction)=deliver(editorInput=true) {it.onAction(action.toPlatform())}
        override fun nativeSwipe(token:ULong,strokes:List<SwipeSummary>)=deliver(editorInput=true) {view->
            strokes.forEach {view.retiringInput.contact(epoch,it.id,it.finished)}
            view.onAction(KeyAction.NativeInput(token,strokes.map {s->NativeContact(s.id,s.text,s.sliding,s.finished)}))
            // A terminal callback can already be posted when device loss is
            // reported. Deliver its finished taps before canceling held peers.
        }
        override fun engineConfiguration(token:ULong)=deliver(editorInput=true) {
            if(it.surfaceEpoch==epoch&&it.surface!=null)it.onConfiguration(token) else discardNativeInput(token)
        }
        override fun uiCommand(command:UiCommand)=deliver {view->
            if(command==UiCommand.DocumentFocus) {view.requestFocus();(view.context.getSystemService(Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager).showSoftInput(view,android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT)}
            else if(command==UiCommand.DocumentSelectAll) view.document?.selectAll()
            else if(command==UiCommand.DocumentCopy||command==UiCommand.DocumentCut) view.document?.let {doc->
                val text=doc.selectedText();if(text.isNotEmpty())(view.context.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager).setPrimaryClip(android.content.ClipData.newPlainText(view.context.getString(R.string.native_clip_text),text))
                if(command==UiCommand.DocumentCut)doc.replaceSelection("")
            }
            else if(command==UiCommand.DocumentPaste) view.document?.let {doc->
                val clipboard=view.context.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                clipboard.primaryClip?.getItemAt(0)?.coerceToText(view.context)?.toString()?.let(doc::replaceSelection)
            }
            else if(command is UiCommand.EditClipboard)view.onEditClipboard(command.id)
            else command.toPlatform()?.let(view.onAction)
        }
        override fun deleteHeld(held:Boolean)=deliver(editorInput=true) {view->
            if(held) {
                if(view.surfaceEpoch==epoch&&view.surface!=null&&view.recoveryActive){view.heldDeleteEpoch=epoch;view.onAction(KeyAction.DeleteHeld(true))}
            }else if(view.heldDeleteEpoch==epoch){view.heldDeleteEpoch=null;view.onAction(KeyAction.DeleteHeld(false))}
        }
        override fun popupSelection()=deliver {it.onPopupSelection()}
        override fun semanticsChanged()=deliver {it.semanticsChanged()}
        override fun surfaceError(reason:String)=deliver {if(it.surfaceEpoch==epoch)it.surfaceFailed(reason)}
        override fun frameReady(generation:ULong)=deliver {
            if(generation.toInt()==it.surfaceGeneration){it.lastSurfaceError=null;it.presentedGeneration=generation.toInt()}
            it.finishRedraws(generation.toInt())
        }
    }
    companion object {
        @JvmStatic private external fun nativeAttach(token:Long,surface:Surface):Boolean
        @JvmStatic private external fun nativeDetach(token:Long)
        @JvmStatic private external fun nativeTouch(token:Long,event:MotionEvent):Boolean
        fun systemPalette(context:Context,dark:Boolean):Palette {
            fun color(id:Int)=context.getColor(id).toUInt()
            return if(dark) Palette(color(android.R.color.system_neutral1_900),color(android.R.color.system_neutral1_800),
                color(android.R.color.system_accent2_700),color(android.R.color.system_neutral1_50),color(android.R.color.system_accent2_100),
                color(android.R.color.system_accent1_200),color(android.R.color.system_accent1_800),color(android.R.color.system_accent1_700),
                color(android.R.color.system_accent1_100),color(android.R.color.system_accent2_200),color(android.R.color.system_neutral2_500),
                color(android.R.color.system_neutral2_200),0xffffb4abU)
            else Palette(color(android.R.color.system_neutral1_50),color(android.R.color.system_neutral1_10),
                color(android.R.color.system_accent2_100),color(android.R.color.system_neutral1_900),color(android.R.color.system_accent2_900),
                color(android.R.color.system_accent1_600),color(android.R.color.system_accent1_0),color(android.R.color.system_accent1_100),
                color(android.R.color.system_accent1_900),color(android.R.color.system_accent2_600),color(android.R.color.system_neutral2_500),
                color(android.R.color.system_neutral2_700),0xffba1a1aU)
        }
    }
}

private fun LayoutAction.toPlatform():KeyAction=when(this) {
    is LayoutAction.Input->when(val a=v1) {
        is Action.Text->KeyAction.Text(a.text,a.x,a.y);Action.Delete->KeyAction.Delete;Action.Space->KeyAction.Space;Action.Enter->KeyAction.Enter
        Action.Convert->KeyAction.Convert;Action.Cancel->KeyAction.Cancel;Action.ToggleKana->KeyAction.ToggleKana
        is Action.SelectCandidate->KeyAction.SelectCandidate(a.id);is Action.MoveCursor->KeyAction.MoveCursor(a.delta)
        is Action.ChangeClause->KeyAction.ChangeClause(a.delta);is Action.CancelSwipe->KeyAction.CancelSwipe(a.id)
        else->error("Unsupported native layout action: $a")
    }
    LayoutAction.Shift->KeyAction.Shift;LayoutAction.CapsLock->KeyAction.CapsLock;LayoutAction.Tab->KeyAction.Tab
    is LayoutAction.Page->when(v1) {Page.LETTERS->KeyAction.ShowKeys;Page.SYMBOLS->KeyAction.SelectSymbolPage(SymbolPage.PRIMARY)
        Page.MORE_SYMBOLS->KeyAction.SelectSymbolPage(SymbolPage.SECONDARY);Page.NUMBER_PAD->KeyAction.SelectSymbolPage(SymbolPage.NUMBER_PAD)
        else->KeyAction.ShowKeys }
    LayoutAction.Emoji->KeyAction.Emoji;LayoutAction.Language->KeyAction.NextLanguage;LayoutAction.LanguagePicker->KeyAction.ShowLanguagePicker
    is LayoutAction.SelectLanguage->KeyAction.SelectKeyboard(id);LayoutAction.Settings->KeyAction.Settings
    is LayoutAction.PreviewSwipeDeletion->KeyAction.PreviewSwipeDeletion(units.toInt());LayoutAction.CommitSwipeDeletion->KeyAction.CommitSwipeDeletion
    LayoutAction.CancelSwipeDeletion->KeyAction.CancelSwipeDeletion;is LayoutAction.MoveTextCursor->KeyAction.MoveTextCursor(delta)
}
private fun UiCommand.toPlatform():KeyAction?=when(this) {
    UiCommand.DocumentSave->KeyAction.DocumentSave;UiCommand.DocumentCancel->KeyAction.DocumentCancel
    UiCommand.Tools->KeyAction.ToggleToolbarMenu;UiCommand.Clipboard->KeyAction.ToggleClipboard;UiCommand.Media->KeyAction.ToggleMedia
    UiCommand.Emoji->KeyAction.Emoji;UiCommand.Delete->KeyAction.Delete;UiCommand.Settings->KeyAction.Settings;UiCommand.Bitwarden->KeyAction.OpenBitwarden
    UiCommand.Voice->KeyAction.ToggleRecording;UiCommand.ImportImages->KeyAction.ImportImages;UiCommand.ShowKeys->KeyAction.ShowKeys
    is UiCommand.SelectLanguage->KeyAction.SelectKeyboard(id);UiCommand.BeginResize->KeyAction.ResizeKeyboard
    is UiCommand.SelectCandidate->KeyAction.SelectCandidate(id);is UiCommand.ResetCandidate->KeyAction.ResetSuggestion(id)
    UiCommand.ToggleClipboard->KeyAction.ToggleClipboardEnabled
    UiCommand.ClearClipboard->KeyAction.ClearClipboard;is UiCommand.PinClipboard->KeyAction.PinClipboard(ids.toSet(),pinned)
    is UiCommand.RemoveClipboard->KeyAction.RemoveClipboard(ids.toSet());is UiCommand.SaveClipboard->KeyAction.SaveClipboard(id,text)
    is UiCommand.PasteClipboard->KeyAction.PasteClipboard(text);is UiCommand.SendImage->KeyAction.SendImage(id)
    is UiCommand.RemoveImage->KeyAction.RemoveImage(id);is UiCommand.KeyboardHeight->KeyAction.SetKeyboardHeight(scale,revision)
    is UiCommand.OneHanded->KeyAction.SetOneHandedMode(OneHandedMode.valueOf(side.name))
    else->null
}
