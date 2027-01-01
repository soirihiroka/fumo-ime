package org.furrysoftwarefoundation.fumokeyboard

import android.content.Intent
import android.graphics.Rect
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.settings.KeyboardLayoutActivity
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_render.KeyboardSurface

/** Invalidates the native context, then verifies a NEW real EGL/Skia surface paints.
 * It does not claim that the device's graphics driver spontaneously failed. */
class RendererRecoveryInstrumentedTest {
    @Test fun failedRendererIsReplacedAndNativePreviewPaintsAgain() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            val field=RustKeyboardView::class.java.getDeclaredField("surface").apply {isAccessible=true}
            var view:RustKeyboardView?=null
            fun locate(root:View) {
                if(root is RustKeyboardView&&root.isShown&&root.width>100&&root.height>50)view=root
                if(root is ViewGroup)repeat(root.childCount){locate(root.getChildAt(it))}
            }
            fun await(message:String,condition:()->Boolean) {
                val end=SystemClock.uptimeMillis()+10_000
                while(SystemClock.uptimeMillis()<end){if(condition())return;SystemClock.sleep(20)}
                assertTrue(message,condition())
            }
            var oldToken=0uL
            await("A real native layout preview is attached") {
                scenario.onActivity {activity->locate(activity.window.decorView)
                    oldToken=(view?.let(field::get) as? KeyboardSurface)?.nativeToken()?:0uL}
                oldToken!=0uL
            }
            val preview=requireNotNull(view)
            scenario.onActivity {requireNotNull(field.get(preview) as? KeyboardSurface).invalidateGraphicsContext()}
            var replacement=0uL
            await("The failed scene is replaced rather than reused") {
                scenario.onActivity {replacement=(field.get(preview) as? KeyboardSurface)?.nativeToken()?:0uL}
                replacement!=0uL&&replacement!=oldToken
            }
            await("The replacement presents visible native key ink") {
                var ready=false;val bounds=Rect()
                scenario.onActivity {
                    ready=preview.isShown&&preview.debugSurfaceState().contains("pending=0")
                    val location=IntArray(2);preview.getLocationOnScreen(location)
                    bounds.set(location[0],location[1],location[0]+preview.width,location[1]+preview.height)
                }
                if(!ready)return@await false
                val image=instrumentation.uiAutomation.takeScreenshot()?:return@await false
                try {
                    if(bounds.left<0||bounds.top<0||bounds.right>image.width||bounds.bottom>image.height)return@await false
                    val luminance=mutableListOf<Int>()
                    for(y in bounds.top+bounds.height()/5 until bounds.bottom-bounds.height()/5 step 2)
                        for(x in bounds.left+bounds.width()/10 until bounds.right-bounds.width()/10 step 2) {
                            val c=image.getPixel(x,y);luminance.add(((c shr 16 and 255)*.2126+(c shr 8 and 255)*.7152+(c and 255)*.0722).toInt())
                        }
                    val sorted=luminance.sorted();val middle=sorted[sorted.size/2]
                    luminance.count {kotlin.math.abs(it-middle)>=32}>luminance.size*.004
                }finally{image.recycle()}
            }
            assertNotEquals(oldToken,replacement)
        }
    }
}
