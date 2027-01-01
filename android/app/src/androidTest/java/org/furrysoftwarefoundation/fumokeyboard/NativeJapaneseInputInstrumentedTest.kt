package org.furrysoftwarefoundation.fumokeyboard

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.PointF
import android.graphics.Rect
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import android.view.inputmethod.InputMethodManager
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings
import org.furrysoftwarefoundation.fumokeyboard.settings.KeyboardLayoutActivity
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.ime_render.KeyboardSurface
import uniffi.ime_render.SemanticSnapshot

/** Real native keys -> Rust interaction/decoder -> external InputConnection.
 * These tests never call decoder actions or alter the user's saved vocabulary. */
@RunWith(AndroidJUnit4::class)
class NativeJapaneseInputInstrumentedTest {
    private val instrumentation=InstrumentationRegistry.getInstrumentation()
    private val automation=instrumentation.uiAutomation
    private val context get()=instrumentation.targetContext
    private val IME get()=context.getSystemService(InputMethodManager::class.java)
        .inputMethodList.single {it.packageName==context.packageName}.id
    private val testContext get()=instrumentation.context
    private val preferences get()=KeyboardPreferences(context)
    private val channel="native-japanese-${UUID.randomUUID()}"
    private data class State(val request:Long=0,val text:String="",val connections:Int=0,val start:Int=0,val end:Int=0)
    private val state=AtomicReference(State())
    private val secure=linkedMapOf<String,String>()
    private var saved:KeyboardSettings?=null
    private var flags=0
    private var registered=false
    private var request=0L
    private var held:Pair<Long,PointF>?=null
    private val receiver=object:BroadcastReceiver(){override fun onReceive(context:Context,intent:Intent){
        if(intent.getStringExtra("channel")==channel&&intent.getLongExtra("requestId",0)>0)
            state.set(State(intent.getLongExtra("requestId",0),intent.getStringExtra("text").orEmpty(),intent.getIntExtra("connections",0),intent.getIntExtra("selectionStart",0),intent.getIntExtra("selectionEnd",0)))
    }}

    @Before fun saveUserState(){
        saved=runBlocking {preferences.settings.first()}
        for(key in listOf("default_input_method","selected_input_method_subtype","show_ime_with_hard_keyboard","enabled_input_methods"))
            secure[key]=shell("settings get secure $key").trim()
        val info=automation.serviceInfo;flags=info.flags
        info.flags=flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS;automation.serviceInfo=info
        context.registerReceiver(receiver,IntentFilter(STATE),Context.RECEIVER_EXPORTED);registered=true
    }
    @After fun restoreUserState(){
        held?.let {(time,point)->runCatching {event(MotionEvent.ACTION_CANCEL,time,point)}}
        shell("input keyevent HOME")
        saved?.let {original->runBlocking {preferences.update {current->original.copy(heightRevision=current.heightRevision)};preferences.settings.first()}}
        secure["default_input_method"]?.takeIf {it.isNotBlank()&&it!="null"}?.let {shell("ime set ${argument(it)}")}
        for(key in listOf("selected_input_method_subtype","show_ime_with_hard_keyboard","enabled_input_methods"))secure[key]?.let {
            shell(if(it=="null")"settings delete secure $key" else "settings put secure $key ${argument(it)}")
        }
        if(registered)context.unregisterReceiver(receiver)
        val info=automation.serviceInfo;info.flags=flags;automation.serviceInfo=info
    }

    @Test fun gojuonPhysicalKanaConvertsAndCommitsToExternalEditor(){
        openIme(GOJUON,"あ")
        tap("に");awaitText("に");tap("ほ");awaitText("にほ");tap("ん");awaitText("にほん")
        tap("Convert Japanese");awaitText("日本")
        var candidate:AccessibilityNodeInfo?=null
        await("Converted native candidate is visible") {candidate=nodes().firstOrNull {
            it.isClickable&&(label(it).trim('"')=="日本"||it.text?.toString()?.trim('"')=="日本")
        };candidate!=null}
        val choice=rect(requireNotNull(candidate));tapPoint(PointF(choice.exactCenterX(),choice.exactCenterY()))
        await("Converted candidate remains in the external editor"){query().text.trim()=="日本"}
        tap("あ")
        await("New kana follows the committed candidate"){val text=query().text;text.startsWith("日本")&&text.endsWith("あ")}
        saveWindow("japanese-gojuon-ime",AccessibilityWindowInfo.TYPE_INPUT_METHOD)
    }

    @Test fun kana12PhysicalCycleFlickDakutenTimeoutAndCancel(){
        openIme(KANA12,"Kana あ")
        val space=rect(waitNode("Space"));val ra=rect(waitNode("Kana ら"))
        assertTrue("Kana12 exposes its actual right-side Space key",space.left>=ra.right)
        tap("Space");awaitText(" ");reset()
        val na=rect(waitNode("Kana な"));flick(na,-na.width()*.65f,0f);awaitText("に")
        val ha=rect(waitNode("Kana は"));flick(ha,0f,ha.height()*.7f);awaitText("にほ")
        val wa=rect(waitNode("Kana わ"));flick(wa,0f,-wa.height()*.7f);awaitText("にほん")
        tap("Space");awaitText("日本")
        tap("Space");await("Repeated Japanese Space cycles conversion") {val text=query().text;text.isNotEmpty()&&text!="日本"}
        reset()
        tap("Kana あ");awaitText("あ");tap("Kana あ");awaitText("い")
        reset()
        val a=rect(waitNode("Kana あ"));flick(a,-a.width()*.65f,0f);awaitText("い")
        reset();tap("Kana か");awaitText("か");tap("Small or voiced kana");awaitText("が")
        reset();tap("Kana あ");awaitText("あ");SystemClock.sleep(800);tap("Kana あ");awaitText("ああ")
        val cursorSpace=rect(waitNode("Space"));val cursor=PointF(cursorSpace.exactCenterX(),cursorSpace.exactCenterY())
        val cursorDown=SystemClock.uptimeMillis();event(MotionEvent.ACTION_DOWN,cursorDown,cursor)
        event(MotionEvent.ACTION_MOVE,cursorDown,PointF(cursor.x-37*density,cursor.y))
        await("Kana12 right-side Space physically scrubs the external caret"){val current=query();current.text=="ああ"&&current.start==current.end&&current.end<2}
        val outside=PointF(cursor.x-37*density,cursor.y-200*density)
        event(MotionEvent.ACTION_MOVE,cursorDown,outside);event(MotionEvent.ACTION_UP,cursorDown,outside)
        awaitText("ああ")
        reset()
        val k=rect(waitNode("Kana か"));val start=PointF(k.exactCenterX(),k.exactCenterY())
        val down=SystemClock.uptimeMillis();event(MotionEvent.ACTION_DOWN,down,start)
        event(MotionEvent.ACTION_MOVE,down,PointF(start.x+k.width()*.65f,start.y))
        event(MotionEvent.ACTION_CANCEL,down,PointF(start.x+k.width()*.65f,start.y));awaitText("")
        tap("Kana か");awaitText("か")
        saveWindow("japanese-kana12-ime",AccessibilityWindowInfo.TYPE_INPUT_METHOD)
    }

    @Test fun japaneseQwertyPhysicalSwipeCancelRecoversWithoutServiceCrash(){
        openIme(QWERTY,"q")
        fun path()="nihon".map {c->rect(waitNode(c.toString())).let {PointF(it.exactCenterX(),it.exactCenterY())}}
        repeat(12) {
            val cancelled=path();val cancelDown=SystemClock.uptimeMillis()
            event(MotionEvent.ACTION_DOWN,cancelDown,cancelled.first())
            for(point in cancelled.drop(1))event(MotionEvent.ACTION_MOVE,cancelDown,point)
            await("Actual Japanese sliding frames reach the external editor"){query().text.isNotEmpty()}
            event(MotionEvent.ACTION_CANCEL,cancelDown,cancelled.last());awaitText("")
        }
        val recovered=path();val down=SystemClock.uptimeMillis()
        event(MotionEvent.ACTION_DOWN,down,recovered.first())
        for(point in recovered.drop(1))event(MotionEvent.ACTION_MOVE,down,point)
        event(MotionEvent.ACTION_UP,down,recovered.last());awaitText("にほん")
        await("Recovered native Japanese candidates include 日本"){nodes().any {label(it).trim('"')=="日本"||it.text?.toString()?.trim('"')=="日本"}}
        val next=waitNode("a");next.refresh()
        android.util.Log.i("FumoJapaneseTest","after recovery a=${rect(next)} windows=${automation.windows}")
        android.util.Log.i("FumoJapaneseTest",shell("dumpsys activity service $IME"))
        saveWindow("japanese-swipe-before-next-key",AccessibilityWindowInfo.TYPE_INPUT_METHOD)
        tapPoint(rect(next).let {PointF(it.exactCenterX(),it.exactCenterY())});awaitText("にほんあ")
        saveWindow("japanese-swipe-cancel-recovered",AccessibilityWindowInfo.TYPE_INPUT_METHOD)
    }

    private data class PreviewState(val frame:Rect,val visible:Rect,val snapshot:SemanticSnapshot,val diagnostic:String)
    private fun previewState(scenario:ActivityScenario<KeyboardLayoutActivity>):PreviewState? {
        val result=AtomicReference<PreviewState?>(null)
        scenario.onActivity {activity->
            fun inspect(view:View){
                if(view is RustKeyboardView&&view.isShown){
                    // Read-only native snapshot access: no synthetic key or
                    // production action bypass. Thumbnails intentionally hide
                    // per-key AX descendants so the card is one layout choice.
                    val field=RustKeyboardView::class.java.getDeclaredField("surface").apply {isAccessible=true}
                    val native=(field.get(view) as? KeyboardSurface)?.semanticSnapshot()
                    if(native!=null&&native.nodes.any {it.label=="あ"}&&native.nodes.any {it.label=="Cancel conversion"}){
                        val origin=IntArray(2);view.getLocationOnScreen(origin)
                        val frame=Rect(origin[0],origin[1],origin[0]+view.width,origin[1]+view.height)
                        val visible=Rect();view.getGlobalVisibleRect(visible)
                        result.set(PreviewState(frame,visible,native,"${view.debugSurfaceState()} measured=${view.measuredWidth}x${view.measuredHeight} actual=${view.width}x${view.height} origin=${origin.toList()} nativeHeight=${native.height}"))
                    }
                }
                if(view is ViewGroup)repeat(view.childCount){inspect(view.getChildAt(it))}
            }
            inspect(activity.window.decorView)
        }
        return result.get()
    }
    @Test fun gojuonNativePreviewShowsFullKanaAndNoUnusedBlackRows(){
        configure(QWERTY)
        val intent=Intent(context,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_id",QWERTY.id)
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            automation.clearCache()
            fun choice(name:String)=nodes(false).firstOrNull {
                it.isCheckable&&it.className?.toString()=="android.widget.RadioButton"&&label(it).contains(name)
            }
            await("Japanese layout radio choices are visible"){choice("QWERTY")!=null&&choice("五十音")!=null}
            requireNotNull(choice("QWERTY")).let {radio->
                // Android removes ACTION_CLICK from an already checked radio.
                if(!radio.isChecked&&!radio.isSelected)assertTrue(radio.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            }
            await("QWERTY choice is selected before thumbnail tap"){choice("QWERTY")?.let {it.isChecked||it.isSelected}==true}
            requireNotNull(choice("五十音")).performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SHOW_ON_SCREEN.id)
            var captured:PreviewState?=null
            await("Gojuon native thumbnail is attached") {captured=previewState(scenario);captured!=null&&requireNotNull(captured).visible.width()>0}
            val target=requireNotNull(captured).visible
            tapPoint(PointF(target.exactCenterX(),target.exactCenterY()))
            await("Physical native-thumbnail tap selects its parent radio card"){choice("五十音")?.let {it.isChecked||it.isSelected}==true}
            SystemClock.sleep(500);automation.waitForIdle(100,2_000)
            await("Native thumbnail settles to its desired size") {
                captured=previewState(scenario)
                captured?.let {kotlin.math.abs(it.frame.height()-it.snapshot.height.toInt())<=1}==true
            }
            val capture=requireNotNull(captured);val preview=capture.frame;val snapshot=capture.snapshot
            android.util.Log.i("FumoJapanesePreview",capture.diagnostic)
            fun keyRect(label:String):Rect {val key=snapshot.nodes.first {it.label==label}
                return Rect(preview.left+key.left.toInt(),preview.top+key.top.toInt(),preview.left+kotlin.math.ceil(key.right).toInt(),preview.top+kotlin.math.ceil(key.bottom).toInt())}
            val vowels="あいうえお".map {keyRect(it.toString())}
            val kana="あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをん"
            assertTrue("Native thumbnail includes every modern kana",kana.all {c->snapshot.nodes.any {it.label==c.toString()}})
            for(cell in vowels)assertTrue("Selected thumbnail vowel is fully onscreen: $cell / ${capture.visible}",capture.visible.contains(cell))
            val bottom=snapshot.nodes.maxOf {it.bottom}.toInt()+preview.top
            val full=requireNotNull(automation.takeScreenshot())
            try {
                val visible=Rect(preview).apply {intersect(capture.visible)}
                saveCrop(full,visible,"japanese-gojuon-preview")
                val dir=File(context.getExternalFilesDir(null),"review").apply {mkdirs()}
                File(dir,"japanese-gojuon-preview-state.txt").writeText("view=$preview visible=${capture.visible} keyBottom=$bottom\n${capture.diagnostic}")
                val y=preview.bottom-vowels.first().height()/2
                val luminances=(visible.left+4 until visible.right-4 step 2).map {x->luminance(full.getPixel(x,y))}
                assertTrue("Actual final thumbnail row contains keys/glyphs, not a flat unused region",luminances.max()-luminances.min()>40)
                assertTrue("Thumbnail contains no unused lower rows; ${capture.diagnostic}",preview.bottom-bottom<=8*density)
                for((index,key) in vowels.withIndex())assertKanaInk(full,key,"あいうえお"[index])
            }finally{full.recycle()}
            val done=rect(waitNode("Done",false));tapPoint(PointF(done.exactCenterX(),done.exactCenterY()))
            await("Done persists the thumbnail-selected Japanese profile") {
                runBlocking {preferences.settings.first().let {it.activeKeyboardId==GOJUON.id&&it.enabledKeyboards==listOf(GOJUON)}}
            }
        }
    }

    private fun configure(profile:EnabledKeyboard)=runBlocking {
        preferences.update {it.copy(enabledKeyboards=listOf(profile),activeKeyboardId=profile.id,
            autoCorrection=false,personalization=false,contactSuggestions=false,suggestions=true,
            lowercaseSuggestions=true,heightScale=1f,keyPreview=true,sound=false,vibration=false,
            followSystemTheme=false,darkTheme=false,splitLandscape=false)}
        preferences.settings.first()
    }
    private fun openIme(profile:EnabledKeyboard,firstKey:String){
        configure(profile);shell("ime enable $IME");shell("settings put secure show_ime_with_hard_keyboard 1")
        val manager=context.getSystemService(InputMethodManager::class.java)
        manager.inputMethodList.firstOrNull {it.packageName!=context.packageName&&(0 until it.subtypeCount).any {i->!it.getSubtypeAt(i).isAuxiliary}}?.let {
            shell("ime enable ${argument(it.id)}");shell("ime set ${argument(it.id)}")
        }
        val method=manager.inputMethodList.single {it.packageName==context.packageName}
        val declared=(0 until method.subtypeCount).map(method::getSubtypeAt)
        val subtype=requireNotNull(declared.firstOrNull {it.getExtraValueOf("ProfileId")==profile.id}) {
            "Framework subtype missing for ${profile.id}; declared=${declared.map {it.getExtraValueOf("ProfileId")}}"
        }
        shell("settings put secure selected_input_method_subtype ${subtype.hashCode()}");shell("ime set $IME")
        shell("am start -W -f 0x10008000 -n ${testContext.packageName}/${PerfEditorActivity::class.java.name} --es channel $channel --es receiverPackage ${context.packageName}")
        val editor=rect(waitNode("Fumo native test editor",false));tapPoint(PointF(editor.exactCenterX(),editor.top+40*density))
        var show=0L
        await("Selected native Japanese layout appears"){
            if(find(firstKey)!=null)true else {val now=SystemClock.uptimeMillis();if(now-show>500){control("show");show=now};false}
        }
        SystemClock.sleep(350);awaitText("")
    }
    private fun reset(){val before=query().connections;control("replace"){putExtra("text","")}
        await("Fresh external connection resets kana cycling"){query().connections>before};awaitText("")}
    private fun control(command:String,extras:Intent.()->Unit={}):State {
        val id=++request;context.sendBroadcast(Intent(CONTROL).setPackage(testContext.packageName)
            .putExtra("channel",channel).putExtra("requestId",id).putExtra("command",command).apply(extras))
        await("External editor acknowledges $command"){state.get().request==id};return state.get()
    }
    private fun query()=control("query")
    private fun awaitText(expected:String)=await("Expected Japanese editor text <$expected>"){query().text==expected}
    private fun await(message:String,ready:()->Boolean){val until=SystemClock.uptimeMillis()+15_000
        do{if(ready())return;SystemClock.sleep(25)}while(SystemClock.uptimeMillis()<until)
        val passed=ready()
        if(!passed){
            android.util.Log.e("FumoJapaneseTest","$message windows=${automation.windows} allNodes=${nodes(false).map {node->"${label(node)}:${node.className}:click=${node.isClickable}:selected=${node.isSelected}:checked=${node.isChecked}:bounds=${rect(node)}:actions=${node.actionList.map {it.id}}"}}")
            runCatching {saveWindow("japanese-failure-${SystemClock.uptimeMillis()}",if(automation.windows.any {it.type==AccessibilityWindowInfo.TYPE_INPUT_METHOD})AccessibilityWindowInfo.TYPE_INPUT_METHOD else AccessibilityWindowInfo.TYPE_APPLICATION)}
        }
        assertTrue("$message; state=${state.get()}, labels=${nodes().map(::label)}",passed)}
    private fun nodes(ime:Boolean=true):List<AccessibilityNodeInfo>{val result=mutableListOf<AccessibilityNodeInfo>()
        fun visit(node:AccessibilityNodeInfo){result+=node;repeat(node.childCount){node.getChild(it)?.let(::visit)}}
        automation.windows.filter {!ime||it.type==AccessibilityWindowInfo.TYPE_INPUT_METHOD}.forEach {it.root?.let(::visit)};return result}
    private fun label(node:AccessibilityNodeInfo)=node.contentDescription?.toString()?.takeIf(String::isNotBlank)?:node.text?.toString().orEmpty()
    private fun find(value:String,ime:Boolean=true)=nodes(ime).firstOrNull {label(it)==value||it.text?.toString()==value}
    private fun waitNode(value:String,ime:Boolean=true):AccessibilityNodeInfo {var node:AccessibilityNodeInfo?=null
        await("Visible native control $value"){node=find(value,ime);node!=null};return requireNotNull(node)}
    private fun rect(node:AccessibilityNodeInfo)=Rect().also(node::getBoundsInScreen)
    private fun tap(value:String){val key=rect(waitNode(value));tapPoint(PointF(key.exactCenterX(),key.exactCenterY()))}
    private fun tapPoint(point:PointF){val down=SystemClock.uptimeMillis();event(MotionEvent.ACTION_DOWN,down,point);event(MotionEvent.ACTION_UP,down,point)}
    private fun flick(key:Rect,dx:Float,dy:Float){val point=PointF(key.exactCenterX(),key.exactCenterY());val down=SystemClock.uptimeMillis()
        event(MotionEvent.ACTION_DOWN,down,point);event(MotionEvent.ACTION_MOVE,down,PointF(point.x+dx,point.y+dy));event(MotionEvent.ACTION_UP,down,PointF(point.x+dx,point.y+dy))}
    private fun event(action:Int,down:Long,point:PointF){SystemClock.sleep(20)
        val event=MotionEvent.obtain(down,SystemClock.uptimeMillis(),action,point.x,point.y,0);event.source=InputDevice.SOURCE_TOUCHSCREEN
        if(action==MotionEvent.ACTION_DOWN)held=down to point
        try{assertTrue(automation.injectInputEvent(event,action!=MotionEvent.ACTION_DOWN))}finally{event.recycle()}
        if(action==MotionEvent.ACTION_UP||action==MotionEvent.ACTION_CANCEL)held=null}
    private fun luminance(color:Int)=(Color.red(color)*299+Color.green(color)*587+Color.blue(color)*114)/1000
    private fun assertKanaInk(image:Bitmap,key:Rect,kana:Char){
        val bg=image.getPixel(key.centerX(),key.top+key.height()/8)
        val ink=Rect();var count=0
        val padX=(key.width()*.12f).toInt();val padY=(key.height()*.12f).toInt()
        for(y in key.top+padY until key.bottom-padY)for(x in key.left+padX until key.right-padX)
            if(kotlin.math.abs(luminance(image.getPixel(x,y))-luminance(bg))>70){if(count++==0)ink.set(x,y,x+1,y+1)else ink.union(x,y,x+1,y+1)}
        assertTrue("$kana renders a readable complete glyph, not an ellipsis: $ink/$key",count>12&&ink.height()>key.height()*.20&&ink.width()>key.width()*.18)
    }
    private fun saveWindow(name:String,kind:Int){val region=Rect().also {automation.windows.first {it.type==kind}.getBoundsInScreen(it)}
        val full=requireNotNull(automation.takeScreenshot());try{saveCrop(full,region,name)}finally{full.recycle()}}
    private fun saveCrop(full:Bitmap,region:Rect,name:String){val crop=Bitmap.createBitmap(full,region.left,region.top,region.width(),region.height())
        try{val dir=File(context.getExternalFilesDir(null),"review").apply {mkdirs()};File(dir,"$name.png").outputStream().use {crop.compress(Bitmap.CompressFormat.PNG,100,it)}}finally{crop.recycle()}}
    private val density get()=context.resources.displayMetrics.density
    private fun shell(command:String)=ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command)).bufferedReader().use {it.readText()}
    private fun argument(value:String):String {require(value.isNotEmpty()&&value.none(Char::isWhitespace));return value}
    private companion object {
        const val CONTROL="org.furrysoftwarefoundation.fumokeyboard.PERF_CONTROL"
        const val STATE="org.furrysoftwarefoundation.fumokeyboard.PERF_STATE"
        val QWERTY=EnabledKeyboard("ja_JP","qwerty")
        val GOJUON=EnabledKeyboard("ja_JP","gojuon")
        val KANA12=EnabledKeyboard("ja_JP","kana12")
    }
}
