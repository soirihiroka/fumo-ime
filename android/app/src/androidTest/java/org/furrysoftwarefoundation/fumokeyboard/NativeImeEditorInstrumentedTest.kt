package org.furrysoftwarefoundation.fumokeyboard

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Color
import android.graphics.PointF
import android.graphics.Rect
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.text.InputType
import android.util.Base64
import android.view.InputDevice
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.util.UUID
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.data.BackspaceSwipeMode
import org.furrysoftwarefoundation.fumokeyboard.data.ClipboardHistory
import org.furrysoftwarefoundation.fumokeyboard.data.EnabledKeyboard
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardKeys
import org.furrysoftwarefoundation.fumokeyboard.core.ShortcutKey
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardSettings
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/** Real service, native accessibility, physical contacts and an external editor.
 * No keyboard Compose tags or private renderer/test shortcut actions are used. */
@RunWith(AndroidJUnit4::class)
class NativeImeEditorInstrumentedTest {
    private val instrumentation=InstrumentationRegistry.getInstrumentation()
    private val automation=instrumentation.uiAutomation
    private val context get()=instrumentation.targetContext
    private val IME get()=context.getSystemService(InputMethodManager::class.java)
        .inputMethodList.single {it.packageName==context.packageName}.id
    private val testContext get()=instrumentation.context
    private val preferences get()=KeyboardPreferences(context)
    private val clipboardStore get()=ClipboardHistory(context.createDeviceProtectedStorageContext())
    private val channel="native-ime-${UUID.randomUUID()}"
    private val clipPrefix="Fumo-native-${UUID.randomUUID()}-"
    private val state=AtomicReference(EditorState())
    private val settings=linkedMapOf<String,String>()
    private var savedPreferences:KeyboardSettings?=null
    private var originalFlags=0
    private var receiverRegistered=false
    private var originalClipboardEnabled:Boolean?=null
    private val activeContacts=mutableSetOf<Contacts>()
    private var requestId=0L
    private val receiver=object:BroadcastReceiver(){override fun onReceive(context:Context,intent:Intent){
        if(intent.getStringExtra("channel")!=channel||intent.getLongExtra("requestId",0)<=0)return
        state.set(EditorState(intent.getLongExtra("requestId",0),intent.getStringExtra("text").orEmpty(),
            intent.getIntExtra("selectionStart",0),intent.getIntExtra("selectionEnd",0),
            intent.getIntExtra("inputType",0),intent.getIntExtra("actions",0),intent.getIntExtra("lastAction",0),intent.getIntExtra("connections",0),intent.getIntExtra("imeBottom",0)))
    }}
    private data class EditorState(val requestId:Long=0,val text:String="",val start:Int=0,val end:Int=0,
        val inputType:Int=0,val actions:Int=0,val lastAction:Int=0,val connections:Int=0,val imeBottom:Int=0)

    @Before fun prepare(){
        for(key in listOf("default_input_method","selected_input_method_subtype","show_ime_with_hard_keyboard","enabled_input_methods"))settings[key]=shell("settings get secure $key").trim()
        savedPreferences=runBlocking {preferences.settings.first()}
        shell("input keyevent HOME")
        val info=automation.serviceInfo;originalFlags=info.flags
        info.flags=info.flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS;automation.serviceInfo=info
        context.registerReceiver(receiver,IntentFilter(STATE),Context.RECEIVER_EXPORTED);receiverRegistered=true
        val profiles=listOf(EN,JA,ZH,RU,ES)
        configure {it.copy(enabledKeyboards=profiles,activeKeyboardId=EN.id,autoCorrection=false,personalization=false,
            keyboardKeys=KeyboardKeys(),nextWordSuggestions=true,emojiSuggestions=true,autoCapitalization=true,doubleSpacePeriod=true,blockPotentiallyOffensive=true,
            contactSuggestions=false,suggestions=true,lowercaseSuggestions=true,swipeTyping=true,heightScale=1f,
            keyPreview=true,sound=false,vibration=false,followSystemTheme=false,darkTheme=false,splitLandscape=false,
            oneHandedMode=org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.OFF)}
        shell("ime enable $IME");shell("settings put secure show_ime_with_hard_keyboard 1")
        val manager=context.getSystemService(InputMethodManager::class.java)
        // Instrumentation restarts this target process, including its IME service.
        // IMMS can retain the dead binding when that same method was already
        // selected. Force a normal framework method transition before launch.
        manager.inputMethodList.firstOrNull {it.packageName!=context.packageName&&(0 until it.subtypeCount).any {index->!it.getSubtypeAt(index).isAuxiliary}}?.let {other->
            shell("ime enable ${quote(other.id)}");shell("ime set ${quote(other.id)}")
        }
        val method=manager.inputMethodList.single {it.packageName==context.packageName}
        val subtype=(0 until method.subtypeCount).map(method::getSubtypeAt).first {it.getExtraValueOf("ProfileId")==EN.id}
        shell("settings put secure selected_input_method_subtype ${subtype.hashCode()}");shell("ime set $IME")
        launchEditor()
    }
    @After fun restore(){
        activeContacts.toList().forEach {runCatching {it.cancel()}}
        // Never clear the user's clipboard/history. Only this run's UUID entries
        // are removed, and the system clipboard is never written by these tests.
        runCatching {clipboardStore.remove(clipboardStore.entries().filter {it.text.startsWith(clipPrefix)}.map {it.id}.toSet())}
        originalClipboardEnabled?.let {clipboardStore.setEnabled(it)}
        shell("input keyevent HOME")
        savedPreferences?.let {saved->runBlocking {preferences.update {current->saved.copy(heightRevision=current.heightRevision)};preferences.settings.first()}}
        settings["default_input_method"]?.takeIf {it.isNotBlank()&&it!="null"}?.let {shell("ime set ${quote(it)}")}
        for(key in listOf("selected_input_method_subtype","show_ime_with_hard_keyboard","enabled_input_methods"))settings[key]?.let {restoreSetting(key,it)}
        if(receiverRegistered)context.unregisterReceiver(receiver)
        val info=automation.serviceInfo;info.flags=originalFlags;automation.serviceInfo=info
    }

    @Test fun adaptiveHitBordersFollowOrdinaryNativeTaps(){
        configure {it.copy(showHitTestBorders=true)}
        reset("");waitNode("q")
        val letters="qwertyuiop"
        fun edges():List<Float> {
            val rectangles=letters.map {bounds(currentNode(waitNode(it.toString())))}
            val image=requireNotNull(automation.takeScreenshot())
            try {
                return rectangles.dropLast(1).map {r->
                    // Read the actual painted black/white touch outline above
                    // the glyphs. No renderer/debug geometry endpoint is used.
                    val radius=(r.width()*.24f).toInt()
                    val xs=((r.right-radius)..(r.right+radius)).filter {x->
                        ((r.top+6*density).toInt()..(r.top+10*density).toInt()).all {y->
                            val c=image.getPixel(x,y)
                            Color.red(c)<40&&Color.green(c)<40&&Color.blue(c)<40
                        }
                    }
                    assertTrue("Live hit border is painted near $r",xs.isNotEmpty())
                    xs.average().toFloat()
                }
            }finally{image.recycle()}
        }
        var previous=edges()
        var text=""
        for(c in "keyboard") {
            tap(c.toString());text+=c;awaitText(text)
            var current=previous
            await("Painted hit borders update after native tap $text") {
                current=edges();current.zip(previous).any {(a,b)->kotlin.math.abs(a-b)>1f}
            }
            android.util.Log.i("FumoAdaptiveTest","text=$text borders=$current")
            previous=current
        }
        saveIme("native-adaptive-after-keyboard")
        val base=letters.dropLast(1).map {bounds(currentNode(waitNode(it.toString()))).right.toFloat()}
        val index=previous.indices.maxBy {kotlin.math.abs(previous[it]-base[it])}
        assertTrue("Context moves an actual touch edge",kotlin.math.abs(previous[index]-base[index])>1f)
        assertTrue("Every hit border stays within painted keycap padding",
            previous.zip(base).all {(edge,cellEdge)->kotlin.math.abs(edge-cellEdge)<=2.65f*density+1f})
        val expected=if(previous[index]>base[index])letters[index]else letters[index+1]
        val r=bounds(currentNode(waitNode(letters[index].toString())))
        val contact=Contacts();contact.down(0,PointF((previous[index]+base[index])/2f,r.exactCenterY()));contact.up(0)
        awaitText(text+expected)
    }

    @Test fun latinPhysicalKeysApostropheShiftPopupAndEditorActions(){
        type("can't");awaitText("can't")
        tap("Space");awaitText("can't ")
        tap("Shift");tap("A");tap("b");awaitText("can't Ab")
        reset("");val shift=waitNode("Shift");tap(shift);tap(shift);tap("A");tap("B");awaitText("AB")
        tap("Shift");tap("c");awaitText("ABc")
        reset("")
        accessibleLong("e")
        val alternative=waitNode("é")
        assertTrue("Native accent choice is independently accessible",alternative.isClickable)
        assertTrue(alternative.performAction(AccessibilityNodeInfo.ACTION_CLICK));awaitText("é")
        reset("")
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES,EditorInfo.IME_ACTION_NONE)
        tap("H");tap("i");tap(".");tap("Space");tap("T");awaitText("Hi. T")
        reset("")
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,EditorInfo.IME_ACTION_NONE)
        tap("a");tap("Enter");awaitText("a\n")
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,EditorInfo.IME_ACTION_SEARCH)
        waitNode("@");val before=query().actions
        tap("Search");await("Search action reaches external InputConnection") {query().actions>before}
        assertEquals(EditorInfo.IME_ACTION_SEARCH,query().lastAction)
        reset("")
        mode(InputType.TYPE_CLASS_NUMBER,EditorInfo.IME_ACTION_DONE)
        await("Numeric editor replaces alphabet keys") {find("q")==null&&find("1")!=null}
        tap("1");awaitText("1")
    }

    @Test fun physicalTapsReachEveryAndroidEditorClassAndTextVariation(){
        // Swipe stays enabled: this is the production transport that used to
        // drop all letter taps in URL and email fields.
        val variations=listOf(InputType.TYPE_TEXT_VARIATION_NORMAL,InputType.TYPE_TEXT_VARIATION_URI,
            InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,InputType.TYPE_TEXT_VARIATION_EMAIL_SUBJECT,
            InputType.TYPE_TEXT_VARIATION_SHORT_MESSAGE,InputType.TYPE_TEXT_VARIATION_LONG_MESSAGE,
            InputType.TYPE_TEXT_VARIATION_PERSON_NAME,InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS,
            InputType.TYPE_TEXT_VARIATION_PASSWORD,InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT,InputType.TYPE_TEXT_VARIATION_FILTER,
            InputType.TYPE_TEXT_VARIATION_PHONETIC,InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS,
            InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)
        val textTypes=variations.map {InputType.TYPE_CLASS_TEXT or it} + listOf(
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS,
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_COMPLETE,
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT)
        for(input in textTypes + InputType.TYPE_NULL) {
            reset("");mode(input,EditorInfo.IME_ACTION_DONE)
            type("az");awaitText("az");tap("Delete");awaitText("a")
            tap("Space");tap("b");awaitText("a b")
        }
        for(input in listOf(InputType.TYPE_CLASS_NUMBER,
            InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED,
            InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD,
            InputType.TYPE_CLASS_PHONE,InputType.TYPE_CLASS_DATETIME,
            InputType.TYPE_CLASS_DATETIME or InputType.TYPE_DATETIME_VARIATION_DATE,
            InputType.TYPE_CLASS_DATETIME or InputType.TYPE_DATETIME_VARIATION_TIME)) {
            control("replace"){putExtra("text","")};awaitText("");mode(input,EditorInfo.IME_ACTION_DONE)
            type("12");awaitText("12");tap("Delete");awaitText("1")
            val actions=query().actions;tap("Done")
            await("Editor action reaches class $input") {query().actions>actions}
        }
        for((variation,value) in listOf(InputType.TYPE_DATETIME_VARIATION_NORMAL to "12:34",
            InputType.TYPE_DATETIME_VARIATION_DATE to "12/31",InputType.TYPE_DATETIME_VARIATION_TIME to "12:34")) {
            control("replace"){putExtra("text","")};awaitText("")
            mode(InputType.TYPE_CLASS_DATETIME or variation,EditorInfo.IME_ACTION_DONE)
            type(value);awaitText(value)
        }
    }

    @Test fun addressFieldsPreservePunctuationAndHostAutocompleteUsesCommitCompletion(){
        for(variation in listOf(InputType.TYPE_TEXT_VARIATION_URI,InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
            InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS)) {
            reset("");mode(InputType.TYPE_CLASS_TEXT or variation,EditorInfo.IME_ACTION_GO)
            type("a.b");awaitText("a.b");tap("Space");tap("Space")
            // The double-space shortcut also applies to address fields.
            val spaced="a.b. "
            awaitText(spaced);tap(".");awaitText("$spaced.")
            val actions=query().actions;tap("Go")
            await("Go action reaches address editor") {query().actions>actions}
        }
        for(languageName in listOf("日本語","中文","English")) {
            mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI,EditorInfo.IME_ACTION_GO)
            choose(languageName)
            for(variation in listOf(InputType.TYPE_TEXT_VARIATION_URI,InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS)) {
                reset("");mode(InputType.TYPE_CLASS_TEXT or variation,EditorInfo.IME_ACTION_GO)
                type("a.b");awaitText("a.b")
            }
        }
        reset("");mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_COMPLETE,EditorInfo.IME_ACTION_DONE)
        type("a");awaitText("a");control("completions")
        tap("host-choice");awaitText("host-choice")
    }

    @Test fun thisCommonWordsAndHeldOutHumanTracesCommitThroughPhysicalSwipes(){
        configure {it.copy(autoCorrection=true,personalization=false,contactSuggestions=false,swipeTyping=true)}
        choose("English")
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,EditorInfo.IME_ACTION_NONE)
        val failures=mutableListOf<String>()
        fun replay(points:List<PointF>,times:List<Long>){
            require(points.size==times.size&&points.size>=2)
            val down=SystemClock.uptimeMillis();var held=false
            fun event(action:Int,index:Int){
                val scheduled=down+times[index];val wait=scheduled-SystemClock.uptimeMillis();if(wait>0)SystemClock.sleep(wait)
                val point=points[index];val e=MotionEvent.obtain(down,scheduled,action,point.x,point.y,0);e.source=InputDevice.SOURCE_TOUCHSCREEN
                try{assertTrue("Physical recorded swipe is accepted",automation.injectInputEvent(e,false))}finally{e.recycle()}
            }
            try{
                event(MotionEvent.ACTION_DOWN,0);held=true
                for(index in 1 until points.lastIndex)event(MotionEvent.ACTION_MOVE,index)
                event(MotionEvent.ACTION_UP,points.lastIndex);held=false
            }finally{if(held){val e=MotionEvent.obtain(down,SystemClock.uptimeMillis(),MotionEvent.ACTION_CANCEL,points.last().x,points.last().y,0);e.source=InputDevice.SOURCE_TOUCHSCREEN;try{automation.injectInputEvent(e,false)}finally{e.recycle()}}}
        }
        fun ideal(word:String,perturbed:Boolean=false):Pair<List<PointF>,List<Long>>{
            // Geometry is freshly queried per word, including after Shift,
            // candidate updates and the previous committed glide.
            val centers=word.map {center(waitNode(it.toString()))}
            val key=bounds(currentNode(waitNode("t")));val points=mutableListOf<PointF>()
            for(segment in 0 until centers.lastIndex)for(step in 0 until 8){
                val f=step/8f;val a=centers[segment];val b=centers[segment+1];val index=points.size
                points+=PointF(a.x+(b.x-a.x)*f+(if(perturbed)kotlin.math.sin(index*.7).toFloat()*key.width()*.09f else 0f),
                    a.y+(b.y-a.y)*f+(if(perturbed)kotlin.math.cos(index*.6).toFloat()*key.height()*.06f else 0f))
            }
            points+=centers.last();return points to points.indices.map {it*16L}
        }
        fun recognize(label:String,word:String,prefix:String,points:List<PointF>,times:List<Long>){
            replay(points,times)
            var correct=false
            val end=SystemClock.uptimeMillis()+3_000
            do{if(query().text==prefix+word){correct=true;break};SystemClock.sleep(25)}while(SystemClock.uptimeMillis()<end)
            val candidates=nodes().filter {it.isLongClickable}.mapNotNull {it.text?.toString()}.distinct()
            android.util.Log.i("FumoNativeUiTest","Swipe regression $label text=${query().text} candidates=$candidates")
            if(!correct)failures+="$label expected=${prefix+word} actual=${query().text} candidates=$candidates"
            else await("Literal $word remains selectable alongside expressions",3_000){
                nodes().any {it.isLongClickable&&(it.text?.toString()==word||it.text?.toString()=="\"$word\"")}
            }
        }
        reset("");ideal("this").let {(p,t)->recognize("ideal-this","this","",p,t)}
        reset("");ideal("this",true).let {(p,t)->recognize("perturbed-this","this","",p,t)}
        // A real glide often passes the final key and lifts below it. Exercise
        // the whole touch pipeline rather than only ideal key-center paths.
        for(overshoot in listOf(.2f,.4f,.55f))for(dwell in listOf(0L,80L)){
            reset("")
            val (path,clock)=ideal("this",true)
            val points=path.toMutableList();val times=clock.toMutableList()
            val end=points.last();val rowPitch=center(waitNode("a")).y-center(waitNode("q")).y
            for(step in 1..6){
                points+=PointF(end.x,end.y+rowPitch*overshoot*step/6f)
                times+=clock.last()+step*12L
            }
            if(dwell>0){points+=PointF(points.last().x,points.last().y);times+=times.last()+dwell}
            recognize("this-below-s-${overshoot}-dwell-$dwell","this","",points,times)
        }
        reset("");var prefix=""
        for(word in listOf("this","is","the","keyboard")){
            ideal(word).let {(p,t)->recognize("sequential-$word",word,prefix,p,t)}
            tap("Space");prefix+="$word "
            try{await("Space commits the literal swipe rather than an expression",3_000){query().text==prefix}}
            catch(error:AssertionError){failures+="Space committed ${query().text}, expected $prefix (an expression must not replace the word)"}
        }
        val fixture=org.json.JSONObject(testContext.assets.open("swipe-regressions/this-human.json").bufferedReader().use {it.readText()})
        val anchors=fixture.getJSONObject("anchors");val sourceQ=anchors.getJSONArray("q");val sourceP=anchors.getJSONArray("p");val sourceA=anchors.getJSONArray("a")
        val traces=fixture.getJSONArray("traces")
        for(index in 0 until traces.length()){
            reset("")
            val q=center(waitNode("q"));val p=center(waitNode("p"));val a=center(waitNode("a"))
            val sample=traces.getJSONObject(index);val input=sample.getJSONArray("points");val points=mutableListOf<PointF>();val times=mutableListOf<Long>()
            for(i in 0 until input.length()){
                val point=input.getJSONArray(i)
                points+=PointF((q.x+(p.x-q.x)*(point.getDouble(0)-sourceQ.getDouble(0))/(sourceP.getDouble(0)-sourceQ.getDouble(0))).toFloat(),
                    (q.y+(a.y-q.y)*(point.getDouble(1)-sourceQ.getDouble(1))/(sourceA.getDouble(1)-sourceQ.getDouble(1))).toFloat())
                times+=point.getLong(2)
            }
            // The target is an assertion only: touch coordinates infer their
            // own starting key, with no Action.Text/GT first-letter seeding.
            recognize("MIT-FUTO-${sample.getLong("id")}","this","",points,times)
        }
        assertTrue("Targeted swipe regressions:\n"+failures.joinToString("\n"),failures.isEmpty())
        saveIme("native-swipe-this-human-regressions")
    }

    @Test fun overlappingContactsApostropheSwipeAndUnicodeGestures(){
        saveIme("native-bitwarden-toolbar")
        val word="can't";swipe(word.map {center(waitNode(it.toString()))});awaitText(word)
        tap("Space");awaitText("can't ")
        reset("")
        val p=center(waitNode("p"));val e=center(waitNode("e"));val o=center(waitNode("o"));val l=center(waitNode("l"))
        val contacts=Contacts();contacts.down(0,p);contacts.down(1,e);contacts.up(1)
        contacts.move(0,o);contacts.move(0,p);contacts.move(0,l);SystemClock.sleep(40);saveIme("native-overlapping-trail");contacts.up(0);tap("e")
        awaitText("people")
        reset("a😀bc")
        val space=center(waitNode("Space"));val d=density
        val cursor=Contacts();cursor.down(0,space);cursor.move(0,PointF(space.x-37*d,space.y))
        await("Space scrub moves without splitting emoji") {val s=query();s.start==s.end&&s.end in setOf(0,1,3,4,5)&&s.end<5}
        val first=query().end
        cursor.move(0,PointF(space.x-13*d,space.y-400*d))
        await("Space scrub keeps working above keyboard") {query().end!=first}
        cursor.move(0,PointF(space.x,space.y-400*d));cursor.up(0)
        assertEquals("a😀bc",query().text)
        await("Scrub reverses to its original insertion position") {query().end==5}
        tap("x");awaitText("a😀bcx")
        configure {it.copy(backspaceSwipeMode=BackspaceSwipeMode.CHARACTERS)}
        reset("one e\u0301👩🏽‍💻")
        val original=query().text;val delete=center(waitNode("Delete"));val erase=Contacts()
        erase.down(0,delete);erase.move(0,PointF(delete.x-20*d,delete.y))
        await("Delete drag previews selection without editing") {val s=query();s.text==original&&s.start<s.end}
        erase.move(0,delete);erase.up(0)
        await("Retracting delete keeps Unicode text") {val s=query();s.text==original&&s.start==s.end}
        swipe(listOf(delete,PointF(delete.x-20*d,delete.y)))
        awaitText("one e\u0301")
    }

    @Test fun nativeCandidatesPickerAndCjkModes(){
        val token="fumo"+UUID.randomUUID().toString().take(8).map { ('a'.code+it.digitToInt(16)).toChar() }.joinToString("")
        type(token);awaitText(token)
        // Reset only a UUID-unique raw suggestion; never clear learning for a
        // pre-existing word in the user's persistent engine database.
        val candidate=waitWhere {it.isLongClickable&&it.text?.toString()=="\"$token\""}
        val before=query().text
        assertNotNull("Voice remains available while composing",waitNode("Voice typing"))
        assertTrue(candidate.performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK))
        waitNode("Reset learned suggestion");assertEquals(before,query().text)
        tap("Close suggestion options");expandSuggestions()
        waitNode("Collapse suggestions");assertNull("Expanded predictions morph the microphone into collapse",find("Voice typing"));await("Covered keys are not exposed") {find("q")==null}
        val expanded=waitWhere {it.isLongClickable&&it.text?.toString()==token}
        assertTrue(expanded.performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK));tap("Reset learned suggestion")
        assertEquals(before,query().text);tap("Collapse suggestions")
        reset("")
        choose("日本語")
        type("nihon");await("Japanese reading reaches real editor") {query().text in setOf("にほn","にほん")}
        automation.waitForIdle(60,2_000)
        val japanese=waitNode("日本");tap(japanese)
        await("Native Japanese candidate commits") {query().text.contains("日本")}
        reset("")
        tap("Keyboard tools")
        // Dense phone keyboards keep the same height across layouts. The
        // seventh Japanese tool is below the initial viewport; reach it through
        // the real native panel scroll rather than assuming every pill fits.
        repeat(4){if(find("Japanese script")==null){
            val scroller=waitWhere {it.isScrollable}
            assertTrue(scroller.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD))
            SystemClock.sleep(60)
        }}
        tap("Japanese script");tap("カタカナ")
        type("ka");awaitText("カ")
        reset("");choose("中文")
        type("nihao");tap(waitNode("你好"));await("Chinese candidate commits") {query().text.contains("你好")}
        reset("");choose("español")
        tap("ñ");awaitText("ñ")
        val q9Table=context.createDeviceProtectedStorageContext().noBackupFilesDir.resolve("rust-ime/q9-table.tsv")
        if(!q9Table.exists()) {
            val q9=EnabledKeyboard("zh_TW","q9");val host=query().text
            configure {it.copy(enabledKeyboards=it.enabledKeyboards+q9)}
            choose("Q9")
            await("Missing Q9 table restores a working native profile") {
                runBlocking {preferences.settings.first()}.currentKeyboard.layout!="q9"&&find("q")!=null&&find("x")!=null
            }
            assertEquals(host,query().text);saveIme("native-q9-setup-fallback")
            tap("x");awaitText(host+"x")
        }
    }

    @Test fun clipboardNativeDocumentAddsPinsEditsPastesAndDeletesOnlyItsEntry(){
        originalClipboardEnabled=clipboardStore.enabled;clipboardStore.setEnabled(true)
        tap("Clipboard history");tap("Add clip")
        val text=clipPrefix+"literal ' 日本\nsecond line"
        setNativeDocument(text);tapOutsideIme("Save clip")
        await("Native document save persists only current text") {clipboardStore.entries().any {it.text==text}}
        waitClip(text)
        assertTrue(waitClip(text).performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK));tap("Pin")
        await("Pin action persists") {clipboardStore.entries().any {it.text==text&&it.pinned}}
        assertTrue(waitClip(text).performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK));tap("Edit")
        val edited=clipPrefix+"edited ' 😀"
        setNativeDocument(edited);tapOutsideIme("Save clip")
        await("Edit preserves entry and pin") {clipboardStore.entries().any {it.text==edited&&it.pinned}}
        tap(waitClip(edited));awaitText(edited)
        // Entry refresh can lag the editor commit while Clipboard remains open.
        // Use the native panel control to decide whether it needs reopening.
        if(find("Back to keyboard")==null){tap("Keyboard tools");tap("Clipboard")}
        assertTrue(waitClip(edited).performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK));tap("Unpin")
        await("Unpin action persists") {clipboardStore.entries().any {it.text==edited&&!it.pinned}}
        assertTrue(waitClip(edited).performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK));tap("Delete")
        await("Delete removes only test entry") {clipboardStore.entries().none {it.text.startsWith(clipPrefix)}}
    }

    @Test fun nativeHebrewArabicAndHindiUseRealKeysAndKeepEmojiQueriesPrivate() {
        val profiles=listOf(EnabledKeyboard("he_IL","qwerty"),EnabledKeyboard("ar_SA","qwerty"),EnabledKeyboard("hi_IN","qwerty"))
        for(profile in profiles) {
            org.furrysoftwarefoundation.fumokeyboard.bridge.LanguageData.ensure(context,profile.locale)
            assertTrue(org.furrysoftwarefoundation.fumokeyboard.bridge.LanguageData.installed(context,profile.locale))
        }
        configure {it.copy(enabledKeyboards=it.enabledKeyboards+profiles)}
        for((profile,word) in profiles.zip(listOf("שלום","مرحبا","नमस्ते"))) {
            choose(profile.name);reset("");type(word);awaitText(word)
            if(profile.locale!="hi_IN") {
                assertTrue("RTL tools are at the right of voice typing",bounds(currentNode(waitNode("Keyboard tools"))).left>bounds(currentNode(waitNode("Voice typing"))).right)
            }
            if(profile.locale=="he_IL") {
                reset("");type("ק");accessibleLong("ק");saveIme("native-he-niqqud-menu",settle=true);tap("◌ָ");awaitText("קָ")
                reset("");type("ג");accessibleLong("'");assertTrue(currentNode(waitNode("׳")).performAction(AccessibilityNodeInfo.ACTION_CLICK));type("ון");awaitText("ג׳ון")
                saveIme("native-he-niqqud")
                reset("");type(word);awaitText(word)
            }
            if(profile.locale=="ar_SA") {
                accessibleLong(".")
                // This large native palette must retain usable individual targets.
                val digit=waitNode("٩");val r=bounds(digit)
                assertTrue("Wrapped alternatives remain on screen",r.left>=imeBounds().left&&r.right<=imeBounds().right)
                saveIme("native-ar-wrapped-menu",settle=true);assertTrue(currentNode(digit).performAction(AccessibilityNodeInfo.ACTION_CLICK));awaitText(word+"٩")
                reset("");type(word);awaitText(word)
            }
            saveIme("native-${profile.locale}")
            // Every dependent mark is a real physical key whose display may use
            // a dotted-circle preview. Only the Unicode sign reaches the host.
            assertFalse(query().text.contains("◌"))
            tap("Space");awaitText("$word ")
            val keyword=when(profile.locale){"he_IL"->"רקטה";"ar_SA"->"صاروخ";else->"रॉकेट"}
            val expected="🚀"
            openEmojiSearch();type(keyword)
            await("Native-script emoji keyword returns its Unicode result") {
                nodes().any {it.text?.toString()?.replace("\uFE0F","")==expected}
            }
            assertEquals("$word ",query().text)
            tap("Back to emoji");tap("Back to keyboard")
        }
        reset("");tap("Shift");tap("भ");type("ारत");awaitText("भारत")
        tap("Delete");awaitText("भार")
        reset("");type("क्");tap("Shift");tap("ष");type("ेत्र");awaitText("क्षेत्र")
        saveIme("native-hi-conjuncts")
    }

    @Test fun sustainedTypingSwipeSearchAndReshowKeepOneServiceProcessUsable() {
        for(locale in listOf("en_US","ja_JP"))org.furrysoftwarefoundation.fumokeyboard.bridge.LanguageData.ensure(context,locale)
        configure {it.copy(personalization=true)}
        val process=android.os.Process.myPid()
        var baselineDescriptors=0
        repeat(40) {cycle->
            reset("")
            swipe("this".map {center(waitNode(it.toString()))});awaitText("this")
            tap("Space");type("test");awaitText("this test")
            openEmojiSearch();type("rocket");waitNode("🚀")
            assertEquals("Search must never change the application's text, cycle $cycle","this test",query().text)
            tap("Back to emoji");tap("Back to keyboard");waitNode("q")
            if(cycle%5==0) {
                choose("日本語");reset("");type("nihon");waitNode("日本");tap("日本");awaitText("日本")
                choose("English")
            }
            shell("input keyevent BACK")
            await("IME hides before the next use, cycle $cycle") {query().imeBottom==0}
            control("show");waitNode("q")
            assertEquals("Repeated use must retain the same target process",process,android.os.Process.myPid())
            val descriptors=java.io.File("/proc/self/fd").list()?.size?:error("Cannot count target process descriptors")
            if(cycle==0)baselineDescriptors=descriptors
            if(cycle%10==0||cycle==39)android.util.Log.i("FumoSustainedUse","cycle=$cycle pid=$process descriptors=$descriptors nativeHeap=${android.os.Debug.getNativeHeapAllocatedSize()}")
            if(cycle==39)assertTrue("Repeated use must not accumulate descriptors: warm=$baselineDescriptors final=$descriptors",descriptors<=baselineDescriptors+16)
        }
        reset("");type("still");tap("Space");type("working");awaitText("still working")
        saveIme("native-sustained-use")
    }

    @Test fun optionalRowsAndFooterRespectEditorModes() {
        mode(InputType.TYPE_CLASS_TEXT, 0)
        reset("")
        assertNull(find("1"))
        val originalSpace = bounds(waitNode("Space"))
        val initialInset = query().imeBottom
        configure { it.copy(keyboardKeys = KeyboardKeys(numberRow = true, comma = false,
            period = false, shortcut = ShortcutKey.LANGUAGE)) }
        waitNode("Next language")
        await("Editor receives the taller alphabet before the first tap") { query().imeBottom > initialInset }
        val row = bounds(waitNode("1"))
        assertTrue(row.bottom <= bounds(waitNode("q")).top + 1)
        assertTrue(bounds(waitNode("Space")).width() > originalSpace.width())
        assertNull(find("Emoji"))
        assertNull(find(","))
        assertNull(find("."))
        tap("q")
        tap("7")
        tap("0")
        awaitText("q70")
        reset("")
        accessibleLong("1")
        assertTrue(currentNode(waitNode("½")).performAction(AccessibilityNodeInfo.ACTION_CLICK))
        awaitText("½")
        val held = Contacts()
        held.down(0, center(waitNode("1")))
        held.move(0, center(waitNode("½")))
        held.up(0)
        awaitText("½½")
        reset("")
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, 0)
        waitNode("@")
        waitNode(".")
        configure { it.copy(keyboardKeys = KeyboardKeys(emojiRow = true)) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD, 0)
        waitNode("1")
        assertNull(find("😂"))
        type("q70")
        awaitText("q70")
        configure { it.copy(keyboardKeys = KeyboardKeys(numberRow = true, passwordNumberRow = false)) }
        await("Password number row independently disabled") { find("1") == null && find("q") != null }
        mode(InputType.TYPE_CLASS_NUMBER, 0)
        waitNode("1")
        assertNull(find("q"))
    }

    @Test fun quickEmojiRowCommitsAndSlidesToToneWithoutOpeningPicker() {
        mode(InputType.TYPE_CLASS_TEXT, 0)
        reset("")
        configure { it.copy(keyboardKeys = KeyboardKeys(emojiRow = true)) }
        val normal = bounds(waitNode("😂"))
        tap("😂")
        awaitText("😂")
        val finger = Contacts()
        finger.down(0, center(waitNode("👍")))
        waitNode("Close emoji variants")
        finger.move(0, center(waitNode("👍🏽")))
        finger.up(0)
        awaitText("😂👍🏽")
        tap("Delete")
        awaitText("😂")
        waitNode("q")
        assertNull(find("Search emoji"))
        configure { it.copy(keyboardKeys = it.keyboardKeys.copy(emojiScale = 1.35f)) }
        await("Larger emoji have wider targets") { find("😂")?.let { bounds(it).width() > normal.width() } == true }
        tap("Numbers and symbols")
        waitNode("Letters")
        await("Symbols row is independent") { find("😂") == null }
        configure { it.copy(keyboardKeys = KeyboardKeys(symbolsEmojiRow = true)) }
        tap("😂")
        awaitText("😂😂")
        tap("Letters")
        waitNode("q")
        await("Main row is off") { find("😂") == null }
    }

    @Test fun strongestNextWordIsCenteredAndSelectable() {
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        for ((first, second, expected) in listOf(
            Triple("how", "are", "you"),
            Triple("let", "me", "know"),
            Triple("talk", "to", "you"),
            Triple("on", "my", "phone"),
        )) {
            reset("$first ")
            type(second)
            tap("Space")
            val prefix = "$first $second "
            awaitText(prefix)
            val prediction = bounds(waitNode(expected))
            assertTrue("Center $expected after $prefix", prediction.contains(imeBounds().centerX(), prediction.centerY()))
            tap(expected)
            await("Centered prediction inserts $expected once") { query().text.trimEnd() == prefix + expected }
        }
    }

    @Test fun englishContextAndTypingControlsAreIndependent() {
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, 0)
        reset("")
        type("thank")
        tap("Space")
        awaitText("thank ")
        waitNode("you")
        tap("you")
        await("Prediction inserts one word") { query().text.trimEnd() == "thank you" }
        configure { it.copy(nextWordSuggestions = false, autoCapitalization = false,
            emojiSuggestions = false, doubleSpacePeriod = false) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES, 0)
        reset("")
        type("thank")
        tap("Space")
        awaitText("thank ")
        await("Next-word suggestions are disabled") { find("you") == null }
        tap("Space")
        awaitText("thank  ")
        type("sob")
        awaitText("thank  sob")
        assertNull(find("😭"))
        reset("")
        tap("Shift")
        type("A")
        awaitText("A")
        configure { it.copy(autoCapitalization = true, doubleSpacePeriod = true, emojiSuggestions = true) }
        reset("")
        type("Sob")
        waitNode("😭")
        tap("Space")
        tap("Space")
        awaitText("Sob. ")
        waitNode("A")
    }

    @Test fun englishContextSupportsContractionsAndEmojiAfterSpace() {
        configure { it.copy(autoCorrection = true) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, 0)
        reset("I ")
        type("cant")
        tap("Space")
        awaitText("I can't ")
        tap("Undo correction")
        awaitText("I cant")
        tap("Space")
        awaitText("I cant ")
        reset("")
        type("love")
        tap("Space")
        awaitText("love ")
        tap("🥰")
        awaitText("love 🥰")
        tap("Delete")
        awaitText("love ")
    }

    @Test fun latinStripBalancesWordsAndEmojiAndCommitsWholePhrases() {
        configure { it.copy(autoCorrection = true, lowercaseSuggestions = false) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT,
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        reset("")
        type("app")
        waitNode("\"app\"")
        assertNull(find("🍎"))
        assertNull(find("🍏"))
        type("le")
        val left = bounds(waitNode("\"apple\""))
        val centerWord = bounds(waitNode("Apple"))
        val red = bounds(waitNode("🍎"))
        val green = bounds(waitNode("🍏"))
        assertTrue("The two word targets stay wider than each emoji",
            left.width() > red.width() && centerWord.width() > green.width())
        assertTrue("Emoji choices fit on the right of the word targets",
            left.right <= centerWord.left + 1 && centerWord.right <= red.left + 1 &&
                red.right <= green.left + 1)
        tap("🍎")
        awaitText("🍎")
        tap("Delete")
        awaitText("")
        for (append in listOf(false, true)) {
            reset("keep ")
            type("ice")
            tap("Space")
            type("cream")
            if (append) tap("Space")
            val prefix = if (append) "keep ice cream " else "keep "
            tap("🍨")
            awaitText(prefix + "🍨")
            tap("Delete")
            awaitText(prefix)
        }
        reset("")
        type("pizza")
        tap("Space")
        tap("🍕")
        awaitText("pizza 🍕")
    }

    @Test fun undoButtonRestoresOriginalWithoutNextWordSuggestions() {
        configure { it.copy(autoCorrection = true, nextWordSuggestions = false) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, 0)
        reset("")
        type("recieve")
        tap("Space")
        awaitText("receive ")
        tap("Undo correction")
        awaitText("recieve")
        waitNode("Voice typing")
        assertNull(find("Undo correction"))
        tap("Space")
        awaitText("recieve ")
    }

    @Test fun englishCaseSuggestionsPreserveLiteralAndRespectTypingSettings() {
        configure { it.copy(autoCorrection = true, lowercaseSuggestions = false) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT,
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        for (expected in listOf("I", "I'm", "Monday", "English", "London", "YouTube",
                "Instagram", "WhatsApp", "TikTok")) {
            reset("")
            type(expected.lowercase().replace("'", ""))
            waitNode(expected)
            tap("Space")
            awaitText("$expected ")
        }
        tap("Undo correction")
        awaitText("tiktok")
        tap("Space")
        awaitText("tiktok ")
        for (choice in listOf("Google", "iPhone", "ChatGPT", "OpenAI", "NASA", "USA",
                "Apple", "March")) {
            reset("")
            type(choice.lowercase())
            waitNode(choice)
            tap("Space")
            awaitText(choice.lowercase() + " ")
        }
        reset("use ")
        type("chatgpt")
        tap("ChatGPT")
        awaitText("use ChatGPT ")
        configure { it.copy(autoCapitalization = false) }
        reset("")
        type("monday")
        waitNode("Monday")
        tap("Space")
        awaitText("monday ")
        configure { it.copy(autoCapitalization = true, lowercaseSuggestions = true) }
        reset("")
        type("monday")
        assertNull(find("Monday"))
        tap("Space")
        awaitText("monday ")
    }

    @Test fun englishContextCapitalizesNamesWithoutRewritingExistingText() {
        configure { it.copy(autoCorrection = true, lowercaseSuggestions = false) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT,
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        reset("")
        type("the")
        tap("Space")
        type("united")
        await("Screen reader identifies the pending correction") {
            find("United")?.stateDescription?.toString() == "Auto-correction"
        }
        tap("Space")
        awaitText("the United ")
        waitNode("States")
        type("states")
        tap("Space")
        awaitText("the United States ")
        tap("Undo correction")
        awaitText("the United states")
        reset("visit ")
        type("newyork")
        tap("Space")
        awaitText("visit New York ")
        tap("Delete")
        awaitText("visit newyork")
        reset("new ")
        type("york")
        tap("Space")
        awaitText("new York ")
        reset("notes. ")
        type("united")
        tap("Space")
        awaitText("notes. united ")
        reset("want ")
        type("togo")
        tap("Space")
        awaitText("want to go ")
        tap("Undo correction")
        awaitText("want togo")
        reset("")
        type("togo")
        tap("Space")
        awaitText("Togo ")
        reset("will ")
        type("bethe")
        tap("Space")
        awaitText("will be the ")
    }

    @Test fun englishAutocorrectRestoresMissingSpacesAndPreservesCompounds() {
        configure { it.copy(autoCorrection = true) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT,
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        for (expected in listOf("with the", "in the", "thank you", "are you", "of the",
                "for example", "for the", "how are", "everyday", "without")) {
            reset("")
            type(expected.replace(" ", ""))
            tap("Space")
            awaitText("$expected ")
        }
        reset("works ")
        type("withthe")
        tap("Space")
        awaitText("works with the ")
        tap("Undo correction")
        awaitText("works withthe")
        tap("Space")
        awaitText("works withthe ")
    }

    @Test fun englishRestoresJoinedPhrasesAndContractions() {
        configure { it.copy(autoCorrection = true, lowercaseSuggestions = false) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT,
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        for (expected in listOf("I love", "I want", "I am", "I don't", "I can't", "I'm going",
                "I am going", "I love you", "how are you", "this is the", "idea", "ahead")) {
            reset("")
            type(expected.lowercase().filter(Char::isLetter))
            tap("Space")
            awaitText("$expected ")
        }
        reset("")
        type("idontknow")
        tap("Space")
        awaitText("I don't know ")
        tap("Delete")
        awaitText("idontknow")
        tap("Space")
        awaitText("idontknow ")
        configure { it.copy(autoCorrection = false) }
        reset("")
        type("imgoing")
        tap("Space")
        awaitText("imgoing ")
    }

    @Test fun englishAutocorrectPreservesNamesAndHonorsUndo() {
        configure { it.copy(autoCorrection = true) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, 0)
        reset("")
        tap("Shift")
        type("Grok")
        tap("Space")
        awaitText("Grok ")
        type("recieve")
        tap("Space")
        awaitText("Grok receive ")
        tap("Delete")
        awaitText("Grok recieve")
        tap("Space")
        awaitText("Grok recieve ")
        type("teh")
        tap("Space")
        awaitText("Grok recieve the ")
        reset("")
        tap("Shift")
        type("Elon")
        tap("Space")
        awaitText("Elon ")
        configure { it.copy(lowercaseSuggestions = false) }
        type("lgbtq")
        tap("LGBTQ")
        awaitText("Elon LGBTQ ")
    }

    @Test fun englishCorrectsSkippedAndRepeatedTapsWithoutChangingValidDoubles() {
        configure { it.copy(autoCorrection = true) }
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        for ((typed, expected) in listOf(
            "wnts" to "wants", "keybooard" to "keyboard", "keyboarrd" to "keyboard", "letter" to "letter",
        )) {
            reset("")
            type(typed)
            awaitText(typed)
            tap("Space")
            awaitText("$expected ")
            if (expected != typed) {
                tap("Delete")
                awaitText(typed)
                tap("Space")
                awaitText("$typed ")
            }
        }
    }

    @Test fun emojiSlideToToneCommitsOnceAndDeletesAsOneGrapheme() {
        val host = "keep "
        reset(host)
        openEmojiSearch()
        type("thumbs")
        tap("Space")
        type("up")
        val finger = Contacts()
        finger.down(0, center(waitNode("👍")))
        waitNode("Close emoji variants")
        finger.move(0, center(waitNode("👍🏽")))
        assertEquals(host, query().text)
        finger.up(0)
        awaitText(host + "👍🏽")
        tap("Back to emoji")
        tap("Delete")
        awaitText(host)
        tap("Back to keyboard")
    }

    @Test fun kaomojiTabScrollsCommitsAndReturnsToEmoji() {
        val prefix = "hello "
        reset(prefix)
        val normalHeight = imeBounds().height()
        tap("Emoji")
        waitNode("Search emoji")
        await("Picker window and controls have expanded together") {
            val window = imeBounds()
            window.height() > normalHeight && window.top == bounds(waitNode("Search emoji")).top
        }
        val tray = imeBounds()
        press("Kaomoji")
        await("Classic text faces start selected") { find("Classic")?.isSelected == true }
        assertEquals(tray, imeBounds())
        assertTrue(waitNode("Kaomoji").isSelected)
        assertNull(find("Search emoji"))
        assertEquals(prefix, query().text)
        press(":-)")
        awaitText(prefix + ":-)")
        press("Delete")
        awaitText(prefix + ":-")
        press("Love")
        await("Scrolling reaches Love") { find("Love")?.isSelected == true && find("(♡‿♡)") != null }
        automation.waitForIdle(130, 2_000)
        press("(♡‿♡)")
        val text = prefix + ":-(♡‿♡)"
        awaitText(text)
        val groups = listOf("Classic","Smiling","Love","Hugging","Flexing","Animals","Surprise","Dancing","Shrug")
        for (step in 0 until 6) {
            if (find("Shrug") != null) break
            val visible = groups.firstNotNullOf { find(it) }
            assertTrue(visible.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD))
            await("Horizontal category scroll advances") { find("Shrug") != null || find(nodeLabel(visible)) == null }
        }
        tap("Shrug")
        val shrug = """¯\_(ツ)_/¯"""
        await("Shrug is selected") { find("Shrug")?.isSelected == true && find(shrug) != null }
        automation.waitForIdle(130, 2_000)
        press(shrug)
        awaitText(text + shrug)
        automation.waitForIdle(130, 2_000)
        assertTrue("Editor updates keep the selected category in view", find("Shrug")?.isSelected == true)
        press("Emoji")
        waitNode("Search emoji")
        assertNull(find("Classic"))
        assertEquals(tray, imeBounds())
        press("Kaomoji")
        waitNode("Classic")
        // Drag the first row above the viewport, then reverse while still
        // holding. The cell should reappear without committing anything.
        val origin = center(waitNode(":-)"))
        val drag = Contacts()
        drag.down(0, origin)
        drag.move(0, PointF(origin.x, tray.top + 2 * density))
        await("Starting row scrolls out") { find(":-)") == null }
        drag.move(0, origin)
        await("Same contact can bring the row back") { find(":-)") != null }
        drag.up(0)
        press("ABC")
        waitNode("q")
        awaitText(text + shrug)
    }

    @Test fun emojiPickerSearchCategoriesVariantsAndEmptyStates(){
        val host="keep this text ";reset(host)
        val ordinaryHeight=imeBounds().height()
        tap("Emoji");waitNode("Search emoji")
        await("Emoji browse uses the compact tray height") {kotlin.math.abs(imeBounds().height()-ordinaryHeight-(124*density).toInt())<=2}
        val categories=listOf("Recently used","Smileys and emotions","People","Animals and nature","Food and drink","Travel and places","Activities","Objects","Symbols","Flags")
        val wideSearch = bounds(waitNode("Search emoji"))
        assertTrue("Search spans most of the header", wideSearch.width() > imeBounds().width() * .7)
        val toggle = waitNode("Emoji categories")
        assertTrue(toggle.stateDescription?.toString() in categories)
        assertFalse(toggle.isScrollable)
        assertTrue("Folded tabs are hidden from accessibility", categories.none { find(it) != null })
        press("Emoji categories")
        await("Category row expands") { find("Recently used") != null && find("Collapse categories") != null }
        val categoryNodes=categories.mapNotNull {find(it)}
        assertTrue("Header exposes a scrollable category strip",categoryNodes.size>=3&&categoryNodes.all {it.isScrollable})
        assertEquals(1,categoryNodes.count {it.isSelected})
        val regions=categoryNodes.map(::bounds)
        regions.zipWithNext().forEach {(a,b)->assertTrue("Category hit targets do not overlap",a.right<=b.left)}
        saveIme("emoji-picker-browse",settle=true)
        fun category(label:String,forward:Boolean){
            repeat(12){if(find(label)!=null){tap(label);return}
                val visible=categories.mapNotNull {find(it)}.first()
                assertTrue(visible.performAction(if(forward)AccessibilityNodeInfo.ACTION_SCROLL_FORWARD else AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD))
                SystemClock.sleep(80)
            };fail("Missing category $label")
        }
        category("Flags",true);await("Selected category is exposed") {find("Flags")?.isSelected==true}
        category("Recently used",false);await("Private/nonpersonalized recents have an empty grid") {nodes().none {it.isLongClickable&&it.text?.toString()?.contains("🏽")==true}}
        press("Collapse categories")
        await("Magnifier restores the field without opening query input") {
            find("Emoji categories")?.stateDescription == "Recently used" &&
                find("Search emoji")?.let { bounds(it) == wideSearch } == true && find("q") == null
        }
        val height=imeBounds().height();tap("Search emoji");waitNode("q")
        await("Search window finishes resizing") {imeBounds().height()!=height}
        automation.waitForIdle(100,2_000);type("rocket")
        await("Emoji results appear while Latin text is still composing") {find("🚀")!=null&&headerQuery("rocket")}
        assertEquals(host,query().text)
        saveIme("emoji-picker-search")
        tap("Search emoji");assertNotNull("Tapping the query keeps it active",find("Back to emoji"))
        tap("Clear emoji search");await("Clear resets query without closing search") {find("Clear emoji search")==null&&find("q")!=null}
        type("zzzzzzzz");tap("Back to emoji");waitNode("Search emoji")
        saveIme("emoji-picker-empty-search")
        assertTrue("Empty results leave controls available",find("Clear emoji search")!=null&&find("Back to keyboard")!=null)
        tap("Search emoji");tap("Clear emoji search");type("thumbs");tap("Space");type("up")
        await("Skin tone result appears") {find("👍")!=null}
        accessibleLong("👍");waitNode("Close emoji variants");saveIme("emoji-picker-variants")
        tap("👍🏽");await("Only the selected emoji reaches the host") {query().text==host+"👍🏽"}
        tap("Back to emoji");tap("Back to keyboard");waitNode("q")
    }

    @Test fun emojiSearchScrollsBothRowsAndKeepsSuggestionsPrivate() {
        val host = "untouched document "
        reset(host)
        val key = bounds(currentNode(waitNode("q")))
        openEmojiSearch()
        type("heart")
        val field = bounds(waitNode("Search emoji"))
        val first = waitNode("❤️")
        assertTrue("Search results sit above the query", bounds(first).bottom <= field.top)
        assertEquals("Search keeps keys in place", key, bounds(currentNode(waitNode("q"))))
        val words = bounds(waitNode("hearts"))
        assertTrue(words.top >= field.bottom && words.bottom <= key.top + 1)
        val results = nodes().filter {
            it.isScrollable && it.text?.isNotEmpty() == true && bounds(it).bottom <= field.top
        }
        assertTrue("Both result rows have accessible cells", results.size >= 12)
        assertEquals(2, results.map { bounds(it).top }.distinct().size)
        val y = bounds(first).exactCenterY()
        val window = imeBounds()
        swipe(listOf(PointF(window.right - 65*density, y), PointF(window.left + 42*density, y)))
        await("Swiping the results reveals later columns") { find("❤️") == null }
        assertEquals(words, bounds(waitNode("hearts")))
        assertEquals("heart", waitNode("Search emoji").text.toString())
        val scrolled = nodes().first { it.isScrollable && bounds(it).bottom <= field.top }
        assertTrue(scrolled.performAction(AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD))
        tap("Delete")
        await("A new query resets horizontal scrolling") {
            find("Search emoji")?.text?.toString() == "hear" && find("👂") != null
        }
        press("heart")
        await("Word choice only edits the private query") {
            find("Search emoji")?.text?.toString() == "heart" && find("❤️") != null
        }
        assertEquals(host, query().text)
        tap("Clear emoji search")
        type("hearts")
        await("Plural search includes the main glyph") { find("❤️") != null }
        assertEquals(host, query().text)
        press("❤️")
        awaitText(host + "❤️")
        tap("Back to emoji")
        tap("Back to keyboard")
        awaitText(host + "❤️")
    }

    @Test fun emojiQueriesAndSwipeDeletionNeverEditHostAcrossScripts(){
        val host="keep 😀 e\u0301 document";reset(host)
        openEmojiSearch();waitNode("q")
        type("smile");await("English query appears in native header") {headerQuery("smile")}
        assertEquals(host,query().text)
        val delete=center(waitNode("Delete"));swipe(listOf(delete,PointF(delete.x-60*density,delete.y)))
        assertEquals(host,query().text)
        tap("Back to emoji");tap("Back to keyboard")
        choose("русский")
        openEmojiSearch();type("кот")
        await("Cyrillic query stays in native query document") {headerQuery("кот")};assertEquals(host,query().text)
        tap("Back to emoji");tap("Back to keyboard");choose("日本語")
        openEmojiSearch();type("nihon")
        await("Japanese query reading appears in its native header") {headerQuery("にほn")||headerQuery("にほん")}
        tap(waitNode("日本"));await("Japanese query conversion stays in search") {headerQuery("日本")}
        assertEquals(host,query().text)
    }

    @Test fun nativeResizeAndThemeSurvivePanelNavigation(){
        val original=imeBounds().height()
        tap("Keyboard tools");waitNode("Close tools");tap("Resize")
        val handle=center(waitNode("Resize keyboard from top"))
        val drag=Contacts();drag.down(0,handle)
        drag.move(0,PointF(handle.x,handle.y-24*density))
        await("Top edge grows immediately while the finger remains held") {kotlin.math.abs(imeBounds().height()-original-24*density)<3*density}
        val heldHeight=imeBounds().height()
        repeat(3){drag.move(0,PointF(handle.x,handle.y-24*density));SystemClock.sleep(32)}
        assertEquals("A stationary physical finger cannot cause resize feedback",heldHeight,imeBounds().height())
        drag.move(0,PointF(handle.x,handle.y-48*density))
        await("Each physical drag increment changes the native height equally") {kotlin.math.abs(imeBounds().height()-original-48*density)<3*density}
        drag.move(0,PointF(handle.x,handle.y+24*density))
        await("Reversing the held top edge shrinks below the starting height") {kotlin.math.abs(imeBounds().height()-original+24*density)<3*density}
        drag.up(0)
        val released=imeBounds().height()
        await("The final native resize reaches persisted settings") {runBlocking {preferences.settings.first()}.heightScale<1f}
        assertEquals("Asynchronous settings feedback cannot undo the released resize",released,imeBounds().height())
        tap("Reset")
        await("Reset restores keyboard height") {imeBounds().height()==original}
        tap("Done");waitNode("q")
        fun backdrop():Int {
            val r=imeBounds();val bitmap=requireNotNull(automation.takeScreenshot())
            return try{bitmap.getPixel(r.centerX(),(r.top+72*density).toInt().coerceAtMost(r.bottom-1))}finally{bitmap.recycle()}
        }
        configure {it.copy(followSystemTheme=false,darkTheme=false)};waitNode("q");val light=backdrop()
        configure {it.copy(darkTheme=true)}
        await("Dark palette changes native canvas") {Color.luminance(backdrop())<Color.luminance(light)}
        tap("Keyboard tools");assertNotNull(waitNode("Settings"));tap("Close tools")
        assertTrue(Color.luminance(backdrop())<Color.luminance(light));assertEquals("",query().text)
    }

    @Test fun broadSpaceLanguagePickerLatchesDragsAndDismissesWithoutResizingEditor(){
        fun editorBounds()=bounds(waitWhere(false){it.contentDescription?.toString()=="Fumo native test editor"})
        val originalIme=imeBounds().height();val originalEditor=editorBounds();val originalInset=query().imeBottom
        val space=center(waitNode("Space"));val hold=Contacts();hold.down(0,space)
        SystemClock.sleep(650);waitNode("Language settings")
        await("Space hold expands a broad native language dialog") {imeBounds().height()>originalIme+100*density}
        assertNull("Broad picker has no X control",find("Close keyboard picker"))
        hold.up(0);waitNode("Language settings")
        assertEquals("A stationary space release leaves the list open", "",query().text)
        assertEquals("Modal growth preserves application editor bounds",originalEditor,editorBounds())
        await("Modal preserves the actual application IME inset") {query().imeBottom==originalInset}
        saveIme("native-broad-language-picker")
        shell("input keyevent BACK")
        await("System Back dismisses only the native picker") {find("Language settings")==null&&imeBounds().height()==originalIme}
        waitNode("q");assertEquals(originalEditor,editorBounds())
        val drag=Contacts();val origin=center(waitNode("Space"));drag.down(0,origin)
        drag.move(0,PointF(origin.x,origin.y-28*density))
        val japanese=waitWhere {nodeLabel(it).contains("日本語")&&it.isClickable}
        assertNull("Quick switcher has no full-popup footer",find("Language settings"))
        assertNull(find("Close keyboard picker"));assertEquals("Quick switching never grows the IME window",originalIme,imeBounds().height())
        saveIme("native-quick-language-switcher");drag.move(0,center(japanese));drag.up(0)
        await("Space slide releases into Japanese without a space insertion") {find("Language settings")==null&&find("Space")!=null}
        assertEquals("",query().text);type("ka");awaitText("か")
        reset("");choose("English");accessibleLong("Space");waitNode("Language settings")
        val modal=imeBounds();val outside=PointF(modal.left+8*density,modal.top+150*density)
        val dismiss=Contacts();dismiss.down(0,outside);dismiss.up(0)
        await("Outside tap dismisses the language dialog") {find("Language settings")==null&&imeBounds().height()==originalIme}
        assertEquals("",query().text);assertEquals(originalEditor,editorBounds())
    }

    @Test fun traditionalZhuyinAndNineKeyCommitThroughRealNativeKeys(){
        val declared=context.getSystemService(InputMethodManager::class.java).inputMethodList
            .single {it.packageName==context.packageName}.let {method->(0 until method.subtypeCount).map(method::getSubtypeAt)}
        assertEquals("Android system picker exposes every native profile",EnabledKeyboard.available.map {it.id}.toSet(),
            declared.map {it.getExtraValueOf("ProfileId")}.toSet())
        for((id,hash) in mapOf("en_US:qwerty" to 1001,"ja_JP:qwerty" to 1002,"en_US:dvorak" to 1003,"zh_CN:qwerty" to 1004,"ja_JP:gojuon" to 1005)) {
            assertEquals("Existing framework identity stays stable for $id",hash,declared.single {it.getExtraValueOf("ProfileId")==id}.hashCode())
        }
        val full=EnabledKeyboard("zh_TW","zhuyin")
        val nine=EnabledKeyboard("zh_TW","zhuyin9")
        configure {it.copy(enabledKeyboards=(it.enabledKeyboards+full+nine).distinct())}
        fun touchKey(label:String) {
            val point=center(waitNode(label));val contacts=Contacts()
            contacts.down(0,point);contacts.up(0)
        }
        for ((profile,labels,reading) in listOf(
            Triple(full,listOf("ㄊ","ㄞ","ˊ","ㄨ","ㄢ"),"ㄊㄞˊㄨㄢ"),
            Triple(nine,listOf("ㄉㄊㄋㄌ","ㄚㄛㄜㄝㄞㄟ","ㄧㄨㄩ","ㄠㄡㄢㄣㄤㄥㄦ"),"2879")
        )) {
            reset("");choose(profile.layoutName)
            if(profile==full) {
                val rows=listOf("ㄅㄉˇˋㄓˊ˙ㄚㄞㄢ","ㄆㄊㄍㄐㄔㄗㄧㄛㄟㄣ","ㄇㄋㄎㄑㄕㄘㄨㄜㄠㄤ","ㄈㄌㄏㄒㄖㄙㄩㄝㄡㄥ")
                val required=rows.flatMap {row->row.map(Char::toString)}+listOf("ㄦ","Space","Delete","Keyboard tools")
                var lastGeometry="No current native sample"
                // IME entrance can reproject accessibility bounds between
                // queries. Sample every current key together, refresh retired
                // nodes and assert the complete geometry state, rather than
                // mixing cached first/last columns with a newer window matrix.
                try {await("Current ortholinear Zhuyin has ten aligned columns and bottom-row ㄦ") {
                    val window=imeBounds();val current=nodes();val sample=mutableMapOf<String,Rect>()
                    for(label in required) {
                        val node=current.firstOrNull {it.text?.toString()==label||nodeLabel(it)==label}
                        if(node==null||!runCatching {node.refresh()}.getOrDefault(false)||!(node.text?.toString()==label||nodeLabel(node)==label))return@await false
                        val rect=bounds(node)
                        if(rect.isEmpty||!window.contains(rect))return@await false
                        sample[label]=rect
                    }
                    val first=sample.getValue("ㄅ");val last=sample.getValue("ㄢ")
                    val aligned=rows.all {row->
                        val cells=row.map {sample.getValue(it.toString())}
                        cells.all {kotlin.math.abs(it.top-cells.first().top)<=1&&kotlin.math.abs(it.width()-first.width())<=1}&&
                            kotlin.math.abs(cells.last().left-last.left)<=1
                    }
                    val er=sample.getValue("ㄦ");val space=sample.getValue("Space");val delete=sample.getValue("Delete")
                    val bottom=kotlin.math.abs(er.top-space.top)<=1&&er.left>=space.right-1&&delete.left>=er.right-1
                    val paintedHeight=window.bottom-sample.getValue("Keyboard tools").top
                    val height=window.width()!=1080||kotlin.math.abs(density-2.75f)>=0.01f||paintedHeight==913
                    lastGeometry="window=$window painted=$paintedHeight aligned=$aligned bottom=$bottom keys=$sample"
                    aligned&&bottom&&height
                }}catch(error:AssertionError){throw AssertionError("Ortholinear Zhuyin geometry: $lastGeometry",error)}
            }
            labels.forEach(::touchKey)
            awaitText(reading)
            val candidate=waitWhere {it.text?.toString() in setOf("臺灣","台灣")}
            assertNull("Traditional Zhuyin must not offer simplified 台湾",find("台湾"))
            val expected=candidate.text.toString()
            val contacts=Contacts();contacts.down(0,center(candidate));contacts.up(0)
            awaitText(expected)
            assertTrue(query().text in setOf("臺灣","台灣"))
            saveIme("native-traditional-${profile.layout}")
            reset("")
            // A fresh InputConnection must retain a native profile which has
            // no corresponding static Android subtype, without a settle delay.
            waitNode(labels.first())
            assertEquals(profile.id,runBlocking {preferences.settings.first()}.currentKeyboard.id)
        }
    }

    @Test fun koreanDubeolsikNativeKeysComposeShiftDeleteAndPredict(){
        val korean=EnabledKeyboard("ko_KR","dubeolsik")
        configure {it.copy(enabledKeyboards=(it.enabledKeyboards+korean).distinct())}
        choose("한국어");waitNode("ㄱ")
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,EditorInfo.IME_ACTION_NONE)
        fun jamo(text:String){for(c in text)tap(c.toString())}
        jamo("ㅎㅏㄴㄱㅡㄹ");awaitText("한글")
        tap("Delete");awaitText("한그");tap("ㄹ");awaitText("한글")
        tap("Space");jamo("ㅎㅏㄱㄱㅛ");awaitText("한글 학교")
        tap("Enter");awaitText("한글 학교\n")
        reset("");tap("Shift");waitNode("ㄲ");tap("ㄲ")
        await("Korean one-shot Shift resets after a tense consonant") {find("ㄱ")!=null&&find("ㄲ")==null}
        tap("ㅏ");awaitText("까")
        reset("");tap("ㅇ");tap("Shift");waitNode("ㅒ");tap("ㅒ");awaitText("얘")
        await("Korean one-shot Shift resets after a shifted vowel") {find("ㅐ")!=null&&find("ㅒ")==null}
        reset("");jamo("ㄱㅏㅂㅅ");awaitText("값")
        tap("Delete");awaitText("갑");tap("ㅅ");awaitText("값");tap("ㅏ");awaitText("갑사")
        reset("");jamo("ㄱㅗㅏ");awaitText("과");tap("Delete");awaitText("고");tap("Delete");awaitText("ㄱ")
        reset("");jamo("ㅎㅏㄴㄱㅜㄱ");awaitText("한국")
        val suggestion=waitWhere {it.isLongClickable&&it.text?.toString()?.let {word->word.startsWith("한국")&&word!="한국"}==true}
        val expected=suggestion.text.toString();val selection=Contacts();selection.down(0,center(suggestion));selection.up(0)
        await("An offline Korean completion reaches the editor") {query().text.trimEnd()==expected}
        reset("");mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD,EditorInfo.IME_ACTION_DONE)
        await("Korean password editor uses ASCII artwork") {find("q")!=null&&find("ㄱ")==null}
        tap("q");awaitText("q")
        mode(InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE,EditorInfo.IME_ACTION_NONE)
        reset("");waitNode("ㄱ");choose("English");tap("q");awaitText("q")
        choose("한국어");reset("");jamo("ㅎㅏㄱㄱㅛ");awaitText("학교")
        saveIme("native-korean-dubeolsik")
    }

    @Test fun chineseLayoutSettingsExposeTraditionalZhuyinWithoutBackingOut(){
        instrumentation.runOnMainSync {
            context.startActivity(Intent(context,org.furrysoftwarefoundation.fumokeyboard.settings.KeyboardLayoutActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","zh_CN"))
        }
        waitWhere(false){it.text?.toString()=="Chinese writing system"}
        val chip=waitWhere(false){it.text?.toString()=="繁體・臺灣"}
        val chipTouch=Contacts();chipTouch.down(0,center(chip));chipTouch.up(0)
        waitWhere(false){it.text?.toString()=="Traditional Chinese (Taiwan) · Zhuyin / 注音"}
        waitWhere(false){it.text?.toString()=="注音 · 標準"}
        val done=waitWhere(false){it.text?.toString()=="Done"}
        val doneTouch=Contacts();doneTouch.down(0,center(done));doneTouch.up(0)
        await("Traditional Zhuyin profile is added through the visible script selector") {
            runBlocking {preferences.settings.first()}.enabledKeyboards.contains(EnabledKeyboard("zh_TW","zhuyin"))
        }
    }

    @Test fun nativeSemanticControlsShowIndependentInkAndCancelWithoutActivation(){
        configure {it.copy(keyEffectStyle=org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle.NONE)}
        val control=bounds(currentNode(waitNode("Keyboard tools")))
        val baseline=requireNotNull(automation.takeScreenshot());val contact=Contacts()
        var held:android.graphics.Bitmap?=null;var cancelled:android.graphics.Bitmap?=null
        val scale=android.provider.Settings.Global.getFloat(context.contentResolver,android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,1f)
            .takeIf {it.isFinite()&&it>=0f}?:1f
        val refresh=context.getSystemService(android.hardware.display.DisplayManager::class.java)
            .getDisplay(android.view.Display.DEFAULT_DISPLAY)?.refreshRate?.takeIf {it>0f}?:60f
        val frameMs=kotlin.math.ceil(1000.0/refresh).toLong()
        val area=control.width()*control.height()
        fun changed(a:android.graphics.Bitmap,b:android.graphics.Bitmap):Int {
            var pixels=0;for(y in control.top until control.bottom)for(x in control.left until control.right)if(a.getPixel(x,y)!=b.getPixel(x,y))pixels++
            return pixels
        }
        fun saveControl(name:String,bitmap:android.graphics.Bitmap){
            val directory=java.io.File(context.getExternalFilesDir(null),"review").apply {mkdirs()}
            val crop=android.graphics.Bitmap.createBitmap(bitmap,control.left,control.top,control.width(),control.height())
            try{java.io.File(directory,"native-ui-control-ripple-$name.png").outputStream().use {crop.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}}finally{crop.recycle()}
        }
        try {
            saveControl("baseline",baseline)
            contact.down(0,PointF(control.left+control.width()/4f,control.exactCenterY()))
            val pressed=SystemClock.uptimeMillis();var changedPixels=0
            // AOSP patterned ink enters over450ms. Observe actual presented
            // pixels within that interval, rather than assuming a110ms sample
            // has already reached a fixed portion of the semantic control.
            await("Native control ink is visible even with key effects disabled",maxOf(100L,(450*scale).toLong()+2*frameMs)){
                held?.recycle();held=requireNotNull(automation.takeScreenshot())
                changedPixels=changed(baseline,requireNotNull(held));changedPixels>area/20
            }
            android.util.Log.i("FumoNativeUiTest","Independent ink bounds=$control changed=$changedPixels area=$area firstObservedMs=${SystemClock.uptimeMillis()-pressed} animatorScale=$scale")
            saveControl("held",requireNotNull(held))
            contact.cancel()
            await("Cancelled control restores its original pixels",maxOf(100L,(825*scale).toLong()+2*frameMs)){
                cancelled?.recycle();cancelled=requireNotNull(automation.takeScreenshot())
                changed(baseline,requireNotNull(cancelled))<area/50
            }
            saveControl("cancelled",requireNotNull(cancelled))
            assertNull("Cancelling never opens tools",find("Close tools"));assertEquals("",query().text)
        }finally{contact.cancel();baseline.recycle();held?.recycle();cancelled?.recycle()}
    }

    @Test fun nativePillRippleFollowsPhysicalPanelScrollAndClipsToCurrentPaintedMask(){
        configure {it.copy(keyEffectStyle=org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle.NONE,
            keyPreview=false,followSystemTheme=false,darkTheme=false)}
        choose("日本語");tap("Keyboard tools")
        waitNode("Close tools")
        await("The tools panel replaces keyboard keys before selecting its Emoji pill") {find("Space")==null}
        val original=bounds(waitNode("Emoji"));val clip=imeBounds()
        assertTrue("The initial pill is fully visible",original.height()>48*density)
        val initial=requireNotNull(automation.takeScreenshot())
        val contact=Contacts();val point=PointF(original.left+original.width()*.7f,original.exactCenterY())
        var moving:android.graphics.Bitmap?=null
        var settled:android.graphics.Bitmap?=null
        try {
            contact.down(0,point);SystemClock.sleep(140)
            // MOVE cancels the press into its bounded exit but keeps native panel
            // scrolling under this contact. No UP/fling changes the final offset.
            contact.move(0,PointF(point.x,point.y-68*density))
            var moved=Rect()
            await("Native pill semantics move with the physical scroll",2_000){
                moved=bounds(waitNode("Emoji"));original.top-moved.top>original.height()
            }
            // Semantics are published during painting; allow two display frames
            // for that exact native geometry to reach the Surface buffer.
            SystemClock.sleep(40)
            moving=requireNotNull(automation.takeScreenshot())
            val presented=bounds(waitNode("Emoji"))
            assertEquals("The sampled pill remains at the same held scroll position",moved,presented)
            assertTrue("The scrolled pill still exposes its entire capsule",moved.height()>48*density)
            contact.cancel();SystemClock.sleep(850)
            settled=requireNotNull(automation.takeScreenshot())
            assertEquals("Cancel stops manipulation without moving the panel",moved,bounds(waitNode("Emoji")))
            assertNotNull("Cancelled scrolling never activates Emoji",find("Close tools"))
            assertEquals("",query().text)
            fun distanceFromPill(x:Float,y:Float):Float {
                val radius=moved.height()/2f
                val dx=(kotlin.math.abs(x-moved.exactCenterX())-(moved.width()/2f-radius)).coerceAtLeast(0f)
                return kotlin.math.hypot(dx,y-moved.exactCenterY())-radius
            }
            val inspection=Rect(original).apply {union(moved)}
            var inside=0;var outside=0;var oldPosition=0;var interiorArea=0
            val live=requireNotNull(moving);val quiet=requireNotNull(settled)
            for(y in inspection.top until inspection.bottom)for(x in inspection.left until inspection.right){
                val distance=distanceFromPill(x+.5f,y+.5f)
                if(distance < -2f)interiorArea++
                val a=live.getPixel(x,y);val b=quiet.getPixel(x,y)
                val difference=kotlin.math.abs(Color.red(a)-Color.red(b))+kotlin.math.abs(Color.green(a)-Color.green(b))+kotlin.math.abs(Color.blue(a)-Color.blue(b))
                if(difference<3)continue
                if(distance < -2f)inside++
                if(distance > 2f){outside++;if(original.contains(x,y))oldPosition++}
            }
            android.util.Log.i("FumoNativeUiTest","Scrolled ink original=$original current=$moved inside=$inside outside=$outside oldPosition=$oldPosition interior=$interiorArea")
            val directory=java.io.File(context.getExternalFilesDir(null),"review").apply {mkdirs()}
            for((name,bitmap)in listOf("before" to initial,"scrolling" to live,"settled" to quiet)){
                val crop=android.graphics.Bitmap.createBitmap(bitmap,clip.left,clip.top,clip.width(),clip.height())
                try{java.io.File(directory,"native-ripple-follows-scroll-$name.png").outputStream().use {crop.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}}finally{crop.recycle()}
            }
            assertTrue("Patterned ink is visible inside the pill at its new physical position",inside>maxOf(20,interiorArea/100))
            assertTrue("Ink follows the actual rounded painted area instead of a rectangular or frozen mask: inside=$inside outside=$outside",outside<=maxOf(8,inside/50))
            assertTrue("Released ink leaves no residual at the pill's old position: $oldPosition",oldPosition<=8)
        } finally {
            contact.cancel();initial.recycle();moving?.recycle();settled?.recycle()
        }
    }

    @Test fun predictiveBackOnNativeModalPreviewsCancelsAndInvokesWithoutHidingIme(){
        val previous=shell("settings get global enable_back_animation").trim()
        shell("settings put global enable_back_animation 1")
        try {
            val originalInset=query().imeBottom
            accessibleLong("Space");waitNode("Language settings")
            await("Native modal keeps the editor inset before Back") {query().imeBottom==originalInset}
            val before=requireNotNull(automation.takeScreenshot());val width=before.width.toFloat();val y=before.height*.55f
            var down=SystemClock.uptimeMillis()
            fun event(action:Int,x:Float){
                val e=MotionEvent.obtain(down,SystemClock.uptimeMillis(),action,x,y,0);e.source=InputDevice.SOURCE_TOUCHSCREEN
                try{assertTrue("Back gesture event accepted",automation.injectInputEvent(e,action!=MotionEvent.ACTION_DOWN))}finally{e.recycle()}
            }
            fun move(from:Float,to:Float){for(step in 1..12){SystemClock.sleep(16);event(MotionEvent.ACTION_MOVE,from+(to-from)*step/12)}}
            try {
                event(MotionEvent.ACTION_DOWN,1f);move(1f,width*.40f);SystemClock.sleep(160)
                val progress=requireNotNull(automation.takeScreenshot());saveIme("native-modal-predictive-back-progress")
                var changed=0;var samples=0
                for(py in before.height/8 until before.height*7/8 step 8)for(px in before.width/8 until before.width*7/8 step 8){samples++;if(before.getPixel(px,py)!=progress.getPixel(px,py))changed++}
                progress.recycle();assertTrue("Native modal itself previews Back beyond the system edge arrow",changed>samples/100)
                move(width*.40f,1f);event(MotionEvent.ACTION_UP,1f);SystemClock.sleep(350)
                waitNode("Language settings");assertEquals(originalInset,query().imeBottom);assertEquals("",query().text)
                saveIme("native-modal-predictive-back-cancelled")
                down=SystemClock.uptimeMillis();event(MotionEvent.ACTION_DOWN,1f);move(1f,width*.65f);event(MotionEvent.ACTION_UP,width*.65f)
                await("Committing modal Back closes only the popup") {find("Language settings")==null&&find("q")!=null&&query().imeBottom==originalInset}
                assertEquals("",query().text)
                down=SystemClock.uptimeMillis();event(MotionEvent.ACTION_DOWN,1f);move(1f,width*.65f);event(MotionEvent.ACTION_UP,width*.65f)
                await("Ordinary keyboard keeps the framework predictive IME hide") {query().imeBottom==0&&nodes().none {nodeLabel(it)=="q"}}
                assertEquals("",query().text)
            } finally {runCatching {event(MotionEvent.ACTION_CANCEL,1f)};before.recycle()}
        } finally {shell(if(previous=="null")"settings delete global enable_back_animation"else "settings put global enable_back_animation ${quote(previous)}")}
    }

    @Test fun japaneseQwertyKeepsTheSameLatinGlyphPixelsAsEnglish(){
        configure {it.copy(keyPreview=false,keyEffectStyle=org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle.NONE,
            followSystemTheme=false,darkTheme=false)}
        data class Glyph(val key:Rect,val ink:Rect,val pixels:Set<Pair<Int,Int>>)
        fun capture(profile:EnabledKeyboard):Glyph {
            val locale=java.util.Locale.forLanguageTag(profile.locale.replace('_','-'))
            choose(locale.getDisplayLanguage(locale))
            reset("")
            await("Selected QWERTY profile and empty composition are ready") {
                runBlocking {preferences.settings.first()}.currentKeyboard.id==profile.id&&query().text.isEmpty()&&find("Clipboard history")!=null
            }
            automation.waitForIdle(60,2_000)
            val key=bounds(currentNode(waitNode("q")));val screenshot=requireNotNull(automation.takeScreenshot())
            // Ignore the numeric hint and cap edges. Only the central lowercase
            // glyph is sampled, relative to its actual native key rectangle.
            val crop=Rect(key.left+(key.width()*.15f).toInt(),key.top+(key.height()*.24f).toInt(),
                key.right-(key.width()*.15f).toInt(),key.top+(key.height()*.90f).toInt())
            val points=mutableSetOf<Pair<Int,Int>>()
            try {
                val keyPixels=android.graphics.Bitmap.createBitmap(screenshot,key.left,key.top,key.width(),key.height())
                val review=java.io.File(context.getExternalFilesDir(null),"review").apply {mkdirs()}
                try{java.io.File(review,"native-q-key-${profile.locale}.png").outputStream().use {keyPixels.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}}finally{keyPixels.recycle()}
                for(y in crop.top until crop.bottom)for(x in crop.left until crop.right) {
                    if(Color.luminance(screenshot.getPixel(x,y))<.40f)points+=(x-key.left) to (y-key.top)
                }
            }finally{screenshot.recycle()}
            assertTrue("A real lowercase q glyph was captured for ${profile.id}",points.size>20)
            assertTrue("Foreground extraction must isolate glyph ink rather than the cap background",points.size<crop.width()*crop.height()/2)
            val ink=Rect(points.minOf {it.first},points.minOf {it.second},points.maxOf {it.first}+1,points.maxOf {it.second}+1)
            android.util.Log.i("FumoNativeUiTest","Q glyph ${profile.id}: key=$key localInk=$ink pixels=${points.size}")
            saveIme("native-q-glyph-${profile.locale}")
            return Glyph(key,ink,points)
        }
        val english=capture(EN);val japanese=capture(JA)
        assertEquals("QWERTY key width is independent of input language",english.key.width(),japanese.key.width())
        assertEquals("QWERTY row height is independent of input language",english.key.height(),japanese.key.height())
        assertTrue("Japanese QWERTY q keeps the Latin glyph width: EN=${english.ink} JA=${japanese.ink}",
            kotlin.math.abs(english.ink.width()-japanese.ink.width())<=1)
        assertTrue("Japanese QWERTY q keeps the Latin glyph height: EN=${english.ink} JA=${japanese.ink}",
            kotlin.math.abs(english.ink.height()-japanese.ink.height())<=1)
        // Minor antialiasing differences may change edge pixels; a locale-selected
        // CJK Latin font changes the actual silhouette, rather than only edges.
        val intersection=english.pixels.intersect(japanese.pixels).size
        val union=english.pixels.union(japanese.pixels).size
        assertTrue("Latin q silhouette stays the same after Japanese selection ($intersection/$union)",intersection.toFloat()/union>=.94f)
        assertEquals("Switching and inspecting glyphs never types into the editor","",query().text)
    }

    @Test fun tabletFullWidthClosesThePhysicalSplitGapInBothDisplayOrientations(){
        val args = InstrumentationRegistry.getArguments()
        org.junit.Assume.assumeTrue("Opt in to temporary tablet display emulation",
            args.getString("emulateTabletDisplay") == "true")
        val manufacturer = args.getString("authorizedManufacturer")
        val model = args.getString("authorizedModel")
        assertTrue("Display emulation requires the approved test device",
            !manufacturer.isNullOrBlank() && !model.isNullOrBlank() &&
                android.os.Build.MANUFACTURER.equals(manufacturer, ignoreCase = true) &&
                android.os.Build.MODEL == model)
        fun sizeOverride()=Regex("""(?m)^Override size:\s*(\d+x\d+)\s*$""").find(shell("wm size"))?.groupValues?.get(1)
        fun densityOverride()=Regex("""(?m)^Override density:\s*(\d+)\s*$""").find(shell("wm density"))?.groupValues?.get(1)
        val originalSize=sizeOverride();val originalDensity=densityOverride()
        val originalRotation=shell("wm user-rotation").trim()
        require(originalRotation=="free"||Regex("lock [0-3]").matches(originalRotation)) {"Unrecognized rotation state: $originalRotation"}
        val originalAutoRotate=shell("settings get system accelerometer_rotation").trim()
        val originalUserRotation=shell("settings get system user_rotation").trim()
        require(originalAutoRotate in setOf("null","0","1"))
        require(originalUserRotation in setOf("null","0","1","2","3"))
        val originalPreferences=runBlocking {preferences.settings.first()}
        var bodyFailure:Throwable?=null
        fun restoreSystem(key:String,value:String) {
            shell(if(value=="null")"settings delete system $key"else "settings put system $key $value")
        }
        fun geometryDiagnostic():String {
            fun observed(read:()->Any?)=runCatching {read().toString()}.getOrElse {"${it.javaClass.simpleName}: ${it.message}"}
            return buildString {
                append("display=").append(observed {context.getSystemService(android.view.WindowManager::class.java).maximumWindowMetrics.bounds})
                append(" configuration=").append(observed {context.resources.configuration.let {
                    "${it.screenWidthDp}x${it.screenHeightDp}dp smallest=${it.smallestScreenWidthDp} density=${it.densityDpi} orientation=${it.orientation}" }})
                append(" wmSize=").append(observed {shell("wm size").trim()})
                append(" wmDensity=").append(observed {shell("wm density").trim()})
                append(" rotation=").append(observed {shell("wm user-rotation").trim()})
                append(" editor=").append(state.get())
                append(" windows=").append(observed {automation.windows.map {window->
                    "id=${window.id},type=${window.type},bounds=${Rect().also(window::getBoundsInScreen)}" }})
                append(" nativeNodes=").append(observed {nodes().filter {nodeLabel(it) in setOf("Keyboard tools","q","t","y","p","Space")}.map {node->
                    "${nodeLabel(node)} window=${node.windowId} bounds=${bounds(node)} visible=${node.isVisibleToUser}" }})
                append(" preferences=").append(observed {runBlocking {preferences.settings.first()}.let {
                    "tablet=${it.tabletLayoutMode},oneHanded=${it.oneHandedMode},splitLandscape=${it.splitLandscape}" }})
            }
        }
        fun awaitGeometry(message:String,condition:()->Boolean) {
            var transientFailure:String?=null
            try {
                await(message) {
                    runCatching(condition).getOrElse {transientFailure="${it.javaClass.simpleName}: ${it.message}";false}
                }
            }catch(failure:Throwable) {
                val diagnostic="lastTransient=$transientFailure ${geometryDiagnostic()}"
                android.util.Log.e("FumoNativeUiTest","Tablet geometry failure: $message $diagnostic",failure)
                throw AssertionError("$message\n$diagnostic",failure)
            }
        }
        fun freshRect(label:String)=bounds(currentNode(waitNode(label)))
        fun gap():Int {val t=freshRect("t");val y=freshRect("y");return y.left-t.right}
        fun settledNative(width:Int) {
            awaitGeometry("Tablet native geometry and visible insets settle at width $width") {
                val window=imeBounds()
                val toolbar=find("Keyboard tools")?.let {bounds(currentNode(it))}
                toolbar!=null&&window.width()==width&&
                    kotlin.math.abs(query().imeBottom-(window.bottom-toolbar.top))<=2&&
                    find("q")!=null&&find("t")!=null&&find("y")!=null&&find("p")!=null
            }
        }
        try {
            shell("wm user-rotation lock 0")
            for((width,height,dpi)in listOf(Triple(1600,2560,240),Triple(2560,1600,240),Triple(2400,3840,480))) {
                shell("wm density $dpi")
                shell("wm size ${width}x$height")
                awaitGeometry("Actual tablet window metrics and density acknowledge ${width}x$height") {
                    val metrics=context.getSystemService(android.view.WindowManager::class.java).maximumWindowMetrics.bounds
                    val configuration=context.resources.configuration
                    metrics.width()==width&&metrics.height()==height&&configuration.densityDpi==dpi&&
                        configuration.smallestScreenWidthDp>=600&&
                        (configuration.orientation==android.content.res.Configuration.ORIENTATION_LANDSCAPE)==(width>height)
                }
                configure {it.copy(oneHandedMode=org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.OFF,
                    tabletLayoutMode=org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.AUTO,
                    splitLandscape=true,keyPreview=false,keyEffectStyle=org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle.NONE)}
                // A new external editor instance fences configuration recreation.
                // Await actual insets and native controls instead of sleeping for
                // an assumed orientation or IME animation duration.
                shell("am start -W -f 0x10008000 -n ${testContext.packageName}/${PerfEditorActivity::class.java.name} --es channel ${quote(channel)} --es receiverPackage ${quote(context.packageName)}")
                val editor=bounds(waitWhere(false){it.contentDescription?.toString()=="Fumo native test editor"})
                val focus=Contacts();focus.down(0,PointF(editor.exactCenterX(),editor.top+40*density));focus.up(0)
                control("show");settledNative(width)
                awaitGeometry("New tablet editor starts empty") {query().text.isEmpty()}
                awaitGeometry("Automatic tablet layout exposes a real central t/y split") {gap()>freshRect("t").width()}
                val splitGap=gap();val originalKeys=("qwertyuiop"+"'").map {it.toString()}
                for(label in originalKeys)assertTrue("Split native key remains independently accessible: $label",freshRect(label).width()>0)
                saveIme("native-tablet-auto-${width}x$height")
                configure {it.copy(tabletLayoutMode=org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.FULL_WIDTH)}
                awaitGeometry("Full width overrides tablet auto-split and the landscape split preference") {kotlin.math.abs(gap())<=1}
                settledNative(width)
                assertTrue("The independently persisted landscape preference is preserved",runBlocking {preferences.settings.first()}.splitLandscape)
                assertEquals(org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.FULL_WIDTH,runBlocking {preferences.settings.first()}.tabletLayoutMode)
                for(label in originalKeys) {
                    val r=freshRect(label);assertTrue("Full-width native key stays on screen: $label",r.left>=0&&r.right<=width&&r.width()>0&&r.height()>0)
                }
                val key=freshRect("q");val image=requireNotNull(automation.takeScreenshot());var ink=0
                try {
                    for(y in key.top+(key.height()*.24f).toInt() until key.top+(key.height()*.9f).toInt())
                        for(x in key.left+(key.width()*.15f).toInt() until key.right-(key.width()*.15f).toInt())
                            if(Color.luminance(image.getPixel(x,y))<.4f)ink++
                }finally{image.recycle()}
                assertTrue("Actual tablet q glyph is painted inside its current native semantic bounds",ink>12)
                val contact=Contacts();contact.down(0,center(waitNode("q")));contact.up(0)
                awaitGeometry("Physical full-width tablet q reaches the editor") {query().text=="q"}
                android.util.Log.i("FumoNativeUiTest","Tablet full-width ${width}x$height autoGap=$splitGap fullGap=${gap()} q=$key densityDpi=${context.resources.configuration.densityDpi}")
                saveIme("native-tablet-full-width-${width}x$height")
            }
        }catch(error:Throwable){bodyFailure=error;throw error}
        finally {
            // Execute every restoration even if an earlier restoration fails.
            // Preserve a primary assertion failure and attach cleanup failures.
            val errors=mutableListOf<Throwable>()
            fun restore(block:()->Unit){runCatching(block).exceptionOrNull()?.let(errors::add)}
            restore {activeContacts.toList().forEach {it.cancel()}}
            restore {shell("input keyevent HOME")}
            restore {shell(if(originalSize==null)"wm size reset"else "wm size $originalSize")}
            restore {shell(if(originalDensity==null)"wm density reset"else "wm density $originalDensity")}
            restore {shell("wm user-rotation $originalRotation")}
            restore {restoreSystem("user_rotation",originalUserRotation)}
            restore {restoreSystem("accelerometer_rotation",originalAutoRotate)}
            restore {configure {current->originalPreferences.copy(heightRevision=current.heightRevision)}}
            restore {awaitGeometry("Original display overrides and rotation settings are restored") {
                sizeOverride()==originalSize&&densityOverride()==originalDensity&&shell("wm user-rotation").trim()==originalRotation&&
                    shell("settings get system accelerometer_rotation").trim()==originalAutoRotate&&
                    shell("settings get system user_rotation").trim()==originalUserRotation
            }}
            val primary=bodyFailure
            if(primary!=null)errors.forEach {primary.addSuppressed(it)}
            else if(errors.isNotEmpty())throw AssertionError("Failed to restore the owned tablet display emulation",errors.first()).apply {errors.drop(1).forEach(::addSuppressed)}
        }
    }

    @Test fun oneHandedNativeViewportTypesAndPhysicallySwitchesSidesThenExpands(){
        val off=org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.OFF
        val left=org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.LEFT
        val right=org.furrysoftwarefoundation.fumokeyboard.core.OneHandedMode.RIGHT
        configure {it.copy(oneHandedMode=off,keyPreview=false,
            keyEffectStyle=org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle.NONE)}
        reset("")
        fun physical(label:String){val point=center(waitNode(label));val contact=Contacts();contact.down(0,point);contact.up(0)}
        fun row()=Rect().apply {set(bounds(currentNode(waitNode("q"))));union(bounds(currentNode(waitNode("p"))))}
        val full=row()
        fun verifyPaintedKey(name:String) {
            automation.waitForIdle(60,2_000)
            val key=bounds(currentNode(waitNode("q")));val image=requireNotNull(automation.takeScreenshot())
            var ink=0
            try {
                for(y in key.top+(key.height()*.24f).toInt() until key.top+(key.height()*.9f).toInt())
                    for(x in key.left+(key.width()*.15f).toInt() until key.right-(key.width()*.15f).toInt())
                        if(Color.luminance(image.getPixel(x,y))<.4f)ink++
            }finally{image.recycle()}
            assertTrue("The native q glyph is visibly painted inside its current accessibility rectangle: $name",ink>12)
            saveIme("native-one-handed-$name")
        }
        configure {it.copy(oneHandedMode=left)}
        await("Left mode changes native geometry") {find("Move keyboard right")!=null&&row().width()<full.width()*.90f}
        val leftRow=row();assertTrue(leftRow.left<=full.left+2);assertTrue(leftRow.right<full.right)
        verifyPaintedKey("left")
        physical("q");physical("Space");awaitText("q ")
        reset("")
        swipe("this".map { center(waitNode(it.toString())) });awaitText("this")
        physical("Space");awaitText("this ");reset("")
        // A real held contact opens the same native popup inside the reduced
        // viewport, then selects an accent with that contact rather than AX.
        val accent=Contacts();accent.down(0,center(waitNode("e")))
        val alternative=waitNode("é");assertTrue(alternative.refresh());val popup=bounds(alternative)
        assertTrue("Popup remains within the one-handed content",popup.left>=leftRow.left-2&&popup.right<=leftRow.right+2)
        // The native alternative and its owned-contact target must stay
        // touchable while the held finger moves above the letter grid.
        val visible=Rect().also {requireNotNull(alternative.window).getBoundsInScreen(it)}
        val popupPoint=PointF(popup.exactCenterX(),popup.exactCenterY())
        assertTrue("The actual accent hit point is within this IME window: $popup / $visible",
            visible.contains(popupPoint.x.toInt(),popupPoint.y.toInt()))
        val display=context.getSystemService(android.view.WindowManager::class.java).maximumWindowMetrics.bounds
        assertTrue("The native popup stays on screen",display.contains(popup))
        android.util.Log.i("FumoNativeUiTest","Physical accent popup=$popup visibleIme=$visible target=$popupPoint")
        saveIme("native-one-handed-accent")
        accent.move(0,popupPoint);accent.up(0);awaitText("é")
        reset("")
        physical("Keyboard tools")
        val tools=bounds(waitNode("Settings"))
        assertTrue("Native panels shrink with the keyboard",tools.left>=leftRow.left-2&&tools.right<=leftRow.right+2)
        physical("Close tools");waitNode("q")
        physical("Move keyboard right")
        await("Native switch-side handle persists Right") {runBlocking {preferences.settings.first()}.oneHandedMode==right&&find("Move keyboard left")!=null&&row().left>leftRow.left}
        val rightRow=row();assertTrue(rightRow.right>=full.right-2);assertTrue(rightRow.left>full.left)
        assertTrue("Both sides have the same compact width",kotlin.math.abs(rightRow.width()-leftRow.width())<=2)
        verifyPaintedKey("right")
        physical("q");physical("Space");awaitText("q ")
        reset("")
        swipe("this".map { center(waitNode(it.toString())) });awaitText("this")
        physical("Space");awaitText("this ");reset("")
        physical("Use full-width keyboard")
        await("Native expand handle persists Off and restores the full grid") {runBlocking {preferences.settings.first()}.oneHandedMode==off&&find("Move keyboard left")==null&&kotlin.math.abs(row().width()-full.width())<=2}
        verifyPaintedKey("off")
        physical("b");physical("Space");awaitText("b ")
    }

    @Test fun predictionExpansionTracksHeldDragAndCancelRestoresItsOrigin(){
        configure {it.copy(keyPreview=false,keyEffectStyle=org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle.NONE)}
        type("a");awaitText("a")
        val original=query().text
        val gridTop=bounds(currentNode(waitNode("q"))).top
        val gridBottom=bounds(currentNode(waitNode("Space"))).bottom
        val gridHeight=gridBottom-gridTop
        assertTrue("Native key grid has a usable drag extent",gridHeight>100*density)
        val start=center(waitWhere {it.isScrollable&&it.isLongClickable&&bounds(it).bottom<=gridTop});val contact=Contacts()
        fun clippedCandidateBottom():Int?=nodes().filter {
            it.isLongClickable&&it.isScrollable&&bounds(it).top>=gridTop&&bounds(it).height()>0
        }.maxOfOrNull {bounds(it).bottom}
        fun heldAt(fraction:Float):Int {
            contact.move(0,PointF(start.x,start.y+fraction*gridHeight))
            val expected=gridTop+fraction*gridHeight
            await("Prediction clip follows held finger at $fraction without release") {
                clippedCandidateBottom()?.let {kotlin.math.abs(it-expected)<=9*density}==true
            }
            val edge=requireNotNull(clippedCandidateBottom())
            android.util.Log.i("FumoNativeUiTest","Held prediction drag fraction=$fraction expectedClipBottom=$expected actualCandidateBottom=$edge gridTop=$gridTop gridHeight=$gridHeight")
            assertEquals("Dragging predictions never commits a candidate",original,query().text)
            saveIme("native-prediction-held-${(fraction*100).toInt()}")
            return edge
        }
        try {
            contact.down(0,start)
            val first=heldAt(.18f)
            val further=heldAt(.42f)
            val retracted=heldAt(.26f)
            assertTrue("Second held MOVE reveals more actual candidate area",further-first>gridHeight*.12f)
            assertTrue("Retracting while held reduces actual candidate area",further-retracted>gridHeight*.08f)
            contact.cancel()
            await("Cancellation restores the original collapsed prediction clip") {find("q")!=null&&clippedCandidateBottom()==null}
            assertEquals(original,query().text)
            saveIme("native-prediction-drag-cancelled")
        }finally{contact.cancel()}
    }

    private fun expandSuggestions() {
        val before=query().text
        val gridTop=bounds(currentNode(waitNode("q"))).top
        val gridHeight=bounds(currentNode(waitNode("Space"))).bottom-gridTop
        val start=center(waitWhere {it.isScrollable&&it.isLongClickable&&bounds(it).bottom<=gridTop})
        val contact=Contacts()
        try {
            contact.down(0,start)
            // Reach the actual full grid extent while held, then release. This
            // exercises the gesture-only affordance without a hidden down button.
            contact.move(0,PointF(start.x,start.y+1.05f*gridHeight))
            waitNode("Collapse suggestions");contact.up(0)
            await("Physical strip swipe expands predictions and morphs the microphone") {find("q")==null&&find("Collapse suggestions")!=null}
            assertEquals("Expanding suggestions does not select a candidate",before,query().text)
        }finally{contact.cancel()}
    }

    private fun headerQuery(text:String):Boolean {val width=imeBounds().width();return nodes().any {it.text?.toString()==text&&bounds(it).width()>width/2}}
    private fun openEmojiSearch(){
        tap("Emoji")
        await("Non-search emoji panel reaches its actual normal window bounds") {
            val search = find("Search emoji")
            search != null && find("Back to emoji") == null && imeBounds().top == bounds(search).top
        }
        val height=imeBounds().height();tap("Search emoji");waitNode("Back to emoji")
        await("Search result strip resizes the IME window") {imeBounds().height()!=height}
        SystemClock.sleep(250);automation.waitForIdle(60,2_000)
    }
    private fun waitClip(text:String):AccessibilityNodeInfo {
        val expected="Clipboard clip $text"
        find(expected)?.let {return it}
        // Native clip cards expose scroll actions; existing user clips remain
        // untouched even when they occupy many pages ahead of the test entry.
        for(step in 0 until 80) {
            find(expected)?.let {return it}
            val card=nodes().firstOrNull {it.isScrollable}?:break
            card.performAction(if(step<10)AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD else AccessibilityNodeInfo.ACTION_SCROLL_FORWARD)
            SystemClock.sleep(50)
        }
        return waitNode(expected)
    }
    private fun setNativeDocument(text:String){
        val field=waitWhere(false){it.isEditable&&it.contentDescription?.toString()=="Clip text"}
        assertTrue(field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT,Bundle().apply {putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,text)}))
        await("Native document exposes updated text") {nodes(false).any {it.isEditable&&it.text?.toString()==text}}
    }
    private fun choose(language:String){
        accessibleLong("Space")
        waitNode("Language settings")
        var choice:AccessibilityNodeInfo?=null
        for(step in 0 until 8){
            choice=nodes().firstOrNull {nodeLabel(it).contains(language,true)&&it.isClickable};if(choice!=null)break
            nodes().firstOrNull {it.isScrollable}?.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD)
            SystemClock.sleep(65)
        }
        tap(choice?:waitWhere {nodeLabel(it).contains(language,true)&&it.isClickable})
        await("Picker closes after native language selection") {find("Language settings")==null&&find("Space")!=null}
    }
    private fun type(text:String){for(c in text)tap(c.toString());automation.waitForIdle(60,2_000)}
    private fun reset(text:String){val before=query().connections;control("replace"){putExtra("text",text)}
        await("External editor replacement creates a fresh InputConnection"){query().connections>before};awaitText(text);waitNode("Space")}
    private fun mode(type:Int,options:Int){val before=query().connections;control("mode"){putExtra("inputType",type);putExtra("imeOptions",options)}
        await("Fresh InputConnection acknowledges editor mode"){val s=query();s.inputType==type&&s.connections>before}}
    private fun configure(transform:(KeyboardSettings)->KeyboardSettings)=runBlocking {preferences.update(transform);preferences.settings.first()}
    private fun launchEditor(){
        shell("am start -W -f 0x10008000 -n ${testContext.packageName}/${PerfEditorActivity::class.java.name} --es channel ${quote(channel)} --es receiverPackage ${quote(context.packageName)}")
        val editor=waitWhere(false){it.contentDescription?.toString()=="Fumo native test editor"}
        val editorBounds=bounds(editor);val focus=Contacts();focus.down(0,PointF(editorBounds.exactCenterX(),editorBounds.top+40*density));focus.up(0)
        var lastShow=0L
        await("External editor shows the selected IME after service binding") {
            if(find("Space")!=null)true else {
                val now=SystemClock.uptimeMillis();if(now-lastShow>500){control("show");lastShow=now};false
            }
        }
        choose("English")
        waitNode("q")
        // Accessibility reports final window coordinates while Android's IME
        // SurfaceControl entrance is still moving the actual touch target.
        SystemClock.sleep(350)
        awaitText("")
    }
    private fun control(command:String,extras:Intent.()->Unit={}):EditorState {
        val id=++requestId
        context.sendBroadcast(Intent(CONTROL).setPackage(testContext.packageName).putExtra("channel",channel).putExtra("requestId",id).putExtra("command",command).apply(extras))
        await("External editor control $command acknowledged",5_000){state.get().requestId==id}
        return state.get()
    }
    private fun query()=control("query")
    private fun awaitText(expected:String) {try {await("External editor text matches expected synthetic input"){query().text==expected}} catch(error:AssertionError) {throw AssertionError("Expected synthetic input <$expected>, actual <${query().text}>",error)}}
    private fun await(message:String,timeout:Long=15_000,condition:()->Boolean){val end=SystemClock.uptimeMillis()+timeout
        do{if(condition())return;SystemClock.sleep(35)}while(SystemClock.uptimeMillis()<end)
        val passed=condition();if(!passed){android.util.Log.e("FumoNativeUiTest","FAIL $message state=${state.get()} labels=${nodes().map {nodeLabel(it)}.filterNot {it.startsWith("Clipboard clip")}} windows=${automation.windows.map {it.toString()}} ");runCatching {saveIme("failure-${SystemClock.uptimeMillis()}")}};assertTrue(message,passed)
    }
    private fun nodes(imeOnly:Boolean=true):List<AccessibilityNodeInfo>{
        val result=mutableListOf<AccessibilityNodeInfo>()
        fun visit(node:AccessibilityNodeInfo){result+=node;repeat(node.childCount){node.getChild(it)?.let(::visit)}}
        automation.windows.filter {!imeOnly||it.type==AccessibilityWindowInfo.TYPE_INPUT_METHOD}.forEach {it.root?.let(::visit)}
        return result
    }
    private fun nodeLabel(node:AccessibilityNodeInfo)=node.contentDescription?.toString()?.takeIf {it.isNotBlank()}?:node.text?.toString().orEmpty()
    private fun find(label:String)=nodes().firstOrNull {nodeLabel(it)==label||it.text?.toString()==label}
    private fun waitNode(label:String):AccessibilityNodeInfo=try {waitWhere {nodeLabel(it)==label||it.text?.toString()==label}}
        catch(failure:AssertionError){throw AssertionError("Missing native control: $label",failure)}
    private fun waitWhere(imeOnly:Boolean=true,predicate:(AccessibilityNodeInfo)->Boolean):AccessibilityNodeInfo {
        var result:AccessibilityNodeInfo?=null;await("Native accessibility control is available"){result=nodes(imeOnly).firstOrNull(predicate);result!=null};return requireNotNull(result)
    }
    private fun bounds(node:AccessibilityNodeInfo)=Rect().also(node::getBoundsInScreen)
    private fun currentNode(initial:AccessibilityNodeInfo):AccessibilityNodeInfo {
        val label=nodeLabel(initial)
        val physicalKey=label.codePointCount(0,label.length)==1||label in setOf("Space","Shift","Enter","Search","Done","Go","Send","Next","Previous")
        val sourceText=initial.text?.toString().orEmpty()
        val sourcePackage=initial.packageName?.toString();val sourceClass=initial.className?.toString()
        val imeTarget=initial.window?.type==AccessibilityWindowInfo.TYPE_INPUT_METHOD
        fun matches(node:AccessibilityNodeInfo)=node.packageName?.toString()==sourcePackage&&node.className?.toString()==sourceClass&&
            (nodeLabel(node)==label||sourceText.isNotEmpty()&&node.text?.toString()==sourceText)
        var candidate:AccessibilityNodeInfo?=initial
        val deadline=SystemClock.uptimeMillis()+3_000
        do {
            val node=candidate
            if(node!=null&&runCatching {node.refresh()}.getOrDefault(false)&&matches(node)) {
                val window=automation.windows.firstOrNull {it.id==node.windowId}
                val r=bounds(node)
                // Native float geometry and WindowManager's integer touchable
                // region can round a shared edge in opposite directions.
                val windowBounds=window?.let {Rect().also(it::getBoundsInScreen).apply {inset(-1,-1)}}
                // Accessibility queries carry a WindowManager transform which
                // can belong to the old full-screen picker while ViewRoot has
                // already contracted. Fence physical key coordinates against
                // the external editor's independently delivered IME insets.
                // Refresh the platform node instead of injecting into stale
                // coordinates or waiting an assumed animation duration.
                val displayBounds=context.getSystemService(android.view.WindowManager::class.java).maximumWindowMetrics.bounds
                val contentTop=if(imeTarget&&physicalKey)displayBounds.bottom-query().imeBottom else Int.MIN_VALUE
                // During entrance the accessibility window and its keys can
                // agree on coordinates below the physical display. Insets may
                // already report the final height; reject that transient too.
                val physicallyVisible=!physicalKey||displayBounds.contains(r)&&
                    (windowBounds?.bottom?:Int.MAX_VALUE)<=displayBounds.bottom+2
                // A stale window transform can shift an interior key by a
                // whole row while it still lies inside the visible keyboard.
                // Check the native window coordinates against the independently
                // projected screen coordinates, including on password exit.
                val projected = if (imeTarget && physicalKey && sourceClass == "android.widget.Button") {
                    val local = Rect().also(node::getBoundsInWindow)
                    val parent = node.parent
                    val host = Rect()
                    parent?.getBoundsInWindow(host)
                    !local.isEmpty && !host.isEmpty &&
                        kotlin.math.abs((host.bottom - local.bottom) - (displayBounds.bottom - r.bottom)) <= 2
                } else true
                if(window!=null&&r.width()>0&&r.height()>0&&(!imeTarget||
                    window.type==AccessibilityWindowInfo.TYPE_INPUT_METHOD&&requireNotNull(windowBounds).contains(r)&&
                    (!physicalKey||r.top>=contentTop-1&&physicallyVisible&&projected)))return node
            }
            // Window moves/retired virtual IDs require a new platform query,
            // rather than replaying cached coordinates or delaying input.
            candidate=nodes(imeTarget).firstOrNull(::matches)
        }while(SystemClock.uptimeMillis()<deadline)
        throw AssertionError("No current ${if(imeTarget) "IME " else ""}control with valid window bounds: $label; node=${candidate?.let(::bounds)}; windows=${automation.windows.map {it.type to Rect().also(it::getBoundsInScreen)}}; matches=${nodes(imeTarget).filter(::matches).map {nodeLabel(it) to bounds(it)}}")
    }
    private fun center(node:AccessibilityNodeInfo)=bounds(currentNode(node)).let {PointF(it.exactCenterX(),it.exactCenterY())}
    private fun imeBounds()=Rect().also {automation.windows.first {it.type==AccessibilityWindowInfo.TYPE_INPUT_METHOD}.getBoundsInScreen(it)}
    private fun press(label: String) {
        val finger = Contacts()
        finger.down(0, center(waitNode(label)))
        finger.up(0)
    }
    private fun tap(label:String)=tap(waitNode(label))
    private fun tap(node:AccessibilityNodeInfo){
        val current=currentNode(node);val label=nodeLabel(current);val r=bounds(current)
        android.util.Log.i("FumoNativeUiTest","tap $label at $r")
        if(label.codePointCount(0,label.length)==1||label in setOf("Space","Shift","Enter","Search","Done","Go","Send","Next","Previous")) {
            val contacts=Contacts();contacts.down(0,PointF(r.exactCenterX(),r.exactCenterY()));contacts.up(0)
        }else assertTrue("Native control action accepted: $label",current.performAction(AccessibilityNodeInfo.ACTION_CLICK))
    }
    private fun tapOutsideIme(label:String)=tap(waitWhere(false){nodeLabel(it)==label||it.text?.toString()==label})
    private fun accessibleLong(label:String){assertTrue(currentNode(waitNode(label)).performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK))}
    private fun swipe(points:List<PointF>){val contacts=Contacts();contacts.down(0,points.first());points.drop(1).forEach {contacts.move(0,it)};contacts.up(0)}
    private val density get()=context.resources.displayMetrics.density
    private inner class Contacts {
        private val positions=linkedMapOf<Int,PointF>();private var downTime=0L
        fun down(id:Int,point:PointF){if(positions.isEmpty()){downTime=SystemClock.uptimeMillis();activeContacts+=this};positions[id]=point
            inject(if(positions.size==1)MotionEvent.ACTION_DOWN else MotionEvent.ACTION_POINTER_DOWN or (positions.keys.indexOf(id) shl MotionEvent.ACTION_POINTER_INDEX_SHIFT))}
        fun move(id:Int,point:PointF){positions[id]=point;inject(MotionEvent.ACTION_MOVE)}
        fun cancel(){try{if(positions.isNotEmpty())inject(MotionEvent.ACTION_CANCEL)}finally{positions.clear();activeContacts-=this}}
        fun up(id:Int){inject(if(positions.size==1)MotionEvent.ACTION_UP else MotionEvent.ACTION_POINTER_UP or (positions.keys.indexOf(id) shl MotionEvent.ACTION_POINTER_INDEX_SHIFT));positions.remove(id);if(positions.isEmpty())activeContacts-=this}
        private fun inject(action:Int){
            SystemClock.sleep(if(action==MotionEvent.ACTION_MOVE)75 else 35)
            val properties=positions.keys.map {MotionEvent.PointerProperties().apply {id=it;toolType=MotionEvent.TOOL_TYPE_FINGER}}.toTypedArray()
            val coordinates=positions.values.map {MotionEvent.PointerCoords().apply {x=it.x;y=it.y;pressure=1f;size=1f}}.toTypedArray()
            val event=MotionEvent.obtain(downTime,SystemClock.uptimeMillis(),action,positions.size,properties,coordinates,0,0,1f,1f,0,0,InputDevice.SOURCE_TOUCHSCREEN,0)
            // Queue contact presses independently of application response, like
            // hardware. A synchronous DOWN can turn a short tap into a long hold
            // when instrumentation waits before it has even submitted the UP.
            try{assertTrue("Physical input event accepted",automation.injectInputEvent(event,(action and MotionEvent.ACTION_MASK) !in setOf(MotionEvent.ACTION_DOWN,MotionEvent.ACTION_POINTER_DOWN)))}finally{event.recycle()}
        }
    }
    private fun saveIme(name:String,settle:Boolean=false){
        if(settle) {
            var previous:IntArray?=null;var stable=0;val deadline=SystemClock.uptimeMillis()+2_000
            do {
                val r=imeBounds();val full=requireNotNull(automation.takeScreenshot())
                val image=android.graphics.Bitmap.createBitmap(full,r.left,r.top,r.width(),r.height());full.recycle()
                val pixels=IntArray(image.width*image.height)
                image.getPixels(pixels,0,image.width,0,0,image.width,image.height);image.recycle()
                stable=if(previous?.contentEquals(pixels)==true)stable+1 else 0;previous=pixels
                if(stable>=2)break
                SystemClock.sleep(40)
            }while(SystemClock.uptimeMillis()<deadline)
            assertTrue("Popup painting settles before review capture",stable>=2)
        }
        val r=imeBounds();val full=requireNotNull(automation.takeScreenshot())
        val crop=android.graphics.Bitmap.createBitmap(full,r.left,r.top,r.width(),r.height());full.recycle()
        val directory=java.io.File(context.getExternalFilesDir(null),"review").apply {mkdirs()}
        try{java.io.File(directory,"$name.png").outputStream().use {crop.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}}finally{crop.recycle()}
    }
    private fun shell(command:String)=ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command)).bufferedReader().use {it.readText()}
    // UiAutomation runs argv directly; shell-style quotes become literal text.
    private fun quote(value:String):String {require(value.isNotEmpty()&&value.none(Char::isWhitespace));return value}
    private fun restoreSetting(key:String,value:String){shell(if(value=="null")"settings delete secure $key" else "settings put secure $key ${quote(value)}")}
    private companion object {
        const val CONTROL="org.furrysoftwarefoundation.fumokeyboard.PERF_CONTROL"
        const val STATE="org.furrysoftwarefoundation.fumokeyboard.PERF_STATE"
        val EN=EnabledKeyboard("en_US","qwerty");val JA=EnabledKeyboard("ja_JP","qwerty")
        val ZH=EnabledKeyboard("zh_CN","qwerty");val RU=EnabledKeyboard("ru_RU","cyrillic");val ES=EnabledKeyboard("es_ES","qwerty")
    }
}
