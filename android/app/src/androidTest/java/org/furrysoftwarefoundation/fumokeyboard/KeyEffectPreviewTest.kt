package org.furrysoftwarefoundation.fumokeyboard

import android.accessibilityservice.AccessibilityServiceInfo
import android.graphics.Bitmap
import android.graphics.Rect
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.furrysoftwarefoundation.fumokeyboard.core.KeyEffectStyle
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import org.furrysoftwarefoundation.fumokeyboard.settings.AppearanceSettingsActivity
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Compose navigates settings; native accessibility/touch and real SurfaceView
 * pixels verify the Rust preview. Compose's clock/capture cannot observe it. */
class KeyEffectPreviewTest {
    @get:Rule val compose=createAndroidComposeRule<AppearanceSettingsActivity>()
    private val instrumentation get()=InstrumentationRegistry.getInstrumentation()
    private val automation get()=instrumentation.uiAutomation
    private var heldContact:Pair<Long,Rect>?=null

    @Test fun quickDemoTapsShowNativePopupsAndEffectsOutsideKeycaps(){
        val preferences=KeyboardPreferences(compose.activity)
        val previous=runBlocking {preferences.settings.first()}
        val animator=shell("settings get global animator_duration_scale").trim()
        val info=automation.serviceInfo;val flags=info.flags
        info.flags=flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS;automation.serviceInfo=info
        try {
            shell("settings put global animator_duration_scale 1")
            runBlocking {preferences.update {it.copy(keyPreview=true,keyEffectStyle=KeyEffectStyle.NONE)}}
            compose.onNodeWithText("Key effect",substring=false).performScrollTo();compose.waitForIdle()
            val keys=listOf("F","U","M","O");val original=keys.map {bounds(nativeKey(it))}
            val region=Rect(original.first().left,(original.minOf {it.top}-64*compose.activity.resources.displayMetrics.density).toInt().coerceAtLeast(0),original.last().right,original.maxOf {it.bottom})
            for(style in listOf(KeyEffectStyle.RIPPLE,KeyEffectStyle.GLOW,KeyEffectStyle.SPARKLE,KeyEffectStyle.BOUNCE)){
                runBlocking {preferences.update {it.copy(keyEffectStyle=style,keyPreview=style!=KeyEffectStyle.RIPPLE)}}
                compose.waitForIdle()
                SystemClock.sleep(750) // Native AChoreographer follows the real clock.
                val baseline=capture(region)
                val key=bounds(nativeKey("U"));val down=SystemClock.uptimeMillis()
                touch(MotionEvent.ACTION_DOWN,down,key);SystemClock.sleep(1);touch(MotionEvent.ACTION_UP,down,key)
                SystemClock.sleep(45)
                val painted=capture(region)
                val changed=changes(baseline,painted,region,original)
                assertTrue("$style did not animate after a quick native tap",changed.first>20)
                if(style in setOf(KeyEffectStyle.GLOW,KeyEffectStyle.SPARKLE))assertTrue("$style did not paint outside native key geometry",changed.second>20)
                if(style==KeyEffectStyle.RIPPLE)assertEquals("Material ripple stays within the actual keycap area",0,changed.second)
                assertEquals("Visual effects changed native hit regions",original,keys.map {bounds(nativeKey(it))})
                if(style==KeyEffectStyle.SPARKLE)savePreview(painted)
                painted.recycle();SystemClock.sleep(900)
                val settled=capture(region)
                assertEquals("$style did not retire",0,changes(baseline,settled,region,emptyList()).first)
                settled.recycle();baseline.recycle()
            }
            runBlocking {preferences.update {it.copy(keyEffectStyle=KeyEffectStyle.NONE,keyPreview=true)}}
            compose.waitForIdle()
            SystemClock.sleep(200)
            val before=capture(region);val key=bounds(nativeKey("F"));val down=SystemClock.uptimeMillis()
            touch(MotionEvent.ACTION_DOWN,down,key);SystemClock.sleep(90)
            val held=capture(region)
            assertTrue("Held native preview is visible above keys",changes(before,held,region,original).second>20)
            touch(MotionEvent.ACTION_UP,down,key);held.recycle();before.recycle();SystemClock.sleep(200)
            runBlocking {preferences.update {it.copy(keyPreview=false)}}
            compose.waitForIdle()
            SystemClock.sleep(200)
            val disabled=capture(region);val m=bounds(nativeKey("M"));val noPreview=SystemClock.uptimeMillis()
            touch(MotionEvent.ACTION_DOWN,noPreview,m);SystemClock.sleep(90)
            val pressed=capture(region)
            assertEquals("Disabled preview painted outside the native keys",0,changes(disabled,pressed,region,original).second)
            touch(MotionEvent.ACTION_UP,noPreview,m);disabled.recycle();pressed.recycle()
        }finally{
            heldContact?.let {(down,bounds)->runCatching {touch(MotionEvent.ACTION_CANCEL,down,bounds)}}
            runBlocking {preferences.update {current->previous.copy(heightRevision=current.heightRevision)}}
            shell(if(animator=="null")"settings delete global animator_duration_scale" else "settings put global animator_duration_scale $animator")
            info.flags=flags;automation.serviceInfo=info
        }
    }
    private fun nativeKey(label:String):AccessibilityNodeInfo {
        var found:AccessibilityNodeInfo?=null
        val end=SystemClock.uptimeMillis()+10_000
        fun visit(node:AccessibilityNodeInfo){if(node.contentDescription?.toString()==label&&node.isClickable&&node.isVisibleToUser)found=node
            repeat(node.childCount){node.getChild(it)?.let(::visit)}}
        do {automation.windows.forEach {it.root?.let(::visit)};if(found!=null)return requireNotNull(found);SystemClock.sleep(25)}while(SystemClock.uptimeMillis()<end)
        throw AssertionError("Native effect-preview key $label is missing")
    }
    private fun bounds(node:AccessibilityNodeInfo)=Rect().also(node::getBoundsInScreen)
    private fun touch(action:Int,down:Long,r:Rect){val event=MotionEvent.obtain(down,SystemClock.uptimeMillis(),action,r.exactCenterX(),r.exactCenterY(),0)
        event.source=InputDevice.SOURCE_TOUCHSCREEN
        if(action==MotionEvent.ACTION_DOWN)heldContact=down to Rect(r)
        try{assertTrue(automation.injectInputEvent(event,true));if(action==MotionEvent.ACTION_UP||action==MotionEvent.ACTION_CANCEL)heldContact=null}finally{event.recycle()}
    }
    private fun capture(region:Rect):Bitmap {val full=requireNotNull(automation.takeScreenshot());return try{Bitmap.createBitmap(full,region.left,region.top,region.width(),region.height())}finally{full.recycle()}}
    private fun changes(a:Bitmap,b:Bitmap,region:Rect,keys:List<Rect>):Pair<Int,Int>{var changed=0;var outside=0
        for(y in 0 until a.height step 2)for(x in 0 until a.width step 2)if(a.getPixel(x,y)!=b.getPixel(x,y)){
            changed++;if(keys.none {it.contains(x+region.left,y+region.top)})outside++
        };return changed to outside
    }
    private fun savePreview(bitmap:Bitmap){val directory=java.io.File(instrumentation.targetContext.getExternalFilesDir(null),"review").apply {mkdirs()}
        java.io.File(directory,"native-demo-sparkle.png").outputStream().use {bitmap.compress(Bitmap.CompressFormat.PNG,100,it)}
    }
    private fun shell(command:String)=ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command)).bufferedReader().use {it.readText()}
}
