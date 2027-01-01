package org.furrysoftwarefoundation.fumokeyboard

import android.content.Intent
import android.os.SystemClock
import android.view.ViewGroup
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.settings.KeyboardLayoutActivity
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardProfile
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardUiState
import org.junit.Assert.*
import org.junit.Test
import uniffi.ime_render.*

/** Fault injection reproduces startup exception propagation, not a spontaneous
 * driver failure. The recovered surface uses the real EGL/Skia renderer. */
class NativeStartupRecoveryInstrumentedTest {
    @Test fun constructorFailureBeforeFirstFrameRecoversWithoutKillingTheProcess() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView
            var attempts=0
            scenario.onActivity {activity->
                view=object:RustKeyboardView(activity) {
                    override fun createNativeSurface(configuration:SurfaceConfiguration,width:Float,listener:SurfaceListener):KeyboardSurface {
                        attempts++
                        if(attempts<=2)throw SurfaceException.Rendering("Injected cold renderer initialization failure")
                        return super.createNativeSurface(configuration,width,listener)
                    }
                }
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            val end=SystemClock.uptimeMillis()+10_000
            var ready=false
            while(SystemClock.uptimeMillis()<end&&!ready) {
                scenario.onActivity {ready=attempts>=3&&view.debugSurfaceState().let {"token=null" !in it&&"pending=0" in it&&"holder=true" in it}}
                if(!ready)SystemClock.sleep(20)
            }
            assertTrue("Startup retries create a real attached renderer",ready)
            assertEquals("Only failed constructor calls are retried",3,attempts)
            assertPainted(scenario,view)
            scenario.onActivity {view.close()}
        }
    }
    @Test fun persistentFailureIsBoundedAcrossResizeAndDuplicateShowCallbacks() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView;var attempts=0
            scenario.onActivity {activity->
                view=object:RustKeyboardView(activity) {
                    override fun createNativeSurface(configuration:SurfaceConfiguration,width:Float,listener:SurfaceListener):KeyboardSurface {
                        attempts++;throw SurfaceException.Rendering("Injected persistent startup failure")
                    }
                }
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            await("Initial attempt and three bounded startup retries") {var n=0;scenario.onActivity {n=attempts};n==4}
            scenario.onActivity {
                repeat(30) {index->
                    view.render(KeyboardUiState(KeyboardProfile()).copy(heightScale=1f+index*.001f),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                    view.resume()
                }
                assertEquals("State updates and duplicate show notifications cannot bypass the retry budget",4,attempts)
                view.pause();view.resume()
            }
            await("A genuine hide/show gets its own bounded attempt budget") {var n=0;scenario.onActivity {n=attempts};n==8}
            scenario.onActivity {view.close()}
        }
    }

    @Test fun retiredRendererCannotAcknowledgeReplacementRedraw() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView;val listeners=mutableListOf<SurfaceListener>()
            scenario.onActivity {activity->
                view=object:RustKeyboardView(activity) {
                    override fun createNativeSurface(configuration:SurfaceConfiguration,width:Float,listener:SurfaceListener):KeyboardSurface {
                        listeners.add(listener);return super.createNativeSurface(configuration,width,listener)
                    }
                }
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            assertPainted(scenario,view)
            val surface=RustKeyboardView::class.java.getDeclaredField("surface").apply {isAccessible=true}
            scenario.onActivity {(surface.get(view) as KeyboardSurface).invalidateGraphicsContext()}
            await("A new renderer owns the view") {var n=0;scenario.onActivity {n=listeners.size};n>=2}
            assertPainted(scenario,view)
            var completed=0;var generation=0
            scenario.onActivity {
                generation=RustKeyboardView::class.java.getDeclaredField("surfaceGeneration").apply {isAccessible=true}.getInt(view)
                @Suppress("UNCHECKED_CAST")
                val pending=RustKeyboardView::class.java.getDeclaredField("pendingRedraws").apply {isAccessible=true}.get(view) as ArrayDeque<Pair<Int,Runnable>>
                pending.addLast(generation to Runnable {completed++})
                listeners.first().frameReady(generation.toULong())
            }
            instrumentation.waitForIdleSync()
            scenario.onActivity {assertEquals("A stale renderer must not finish a new surface's drawing callback",0,completed);listeners.last().frameReady(generation.toULong())}
            instrumentation.waitForIdleSync()
            scenario.onActivity {assertEquals(1,completed);view.close()}
        }
    }

    @Test fun recoveryInterruptedByHideAttachesToTheRetainedHolder() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView;var attempts=0
            scenario.onActivity {activity->
                view=object:RustKeyboardView(activity) {
                    override fun createNativeSurface(configuration:SurfaceConfiguration,width:Float,listener:SurfaceListener):KeyboardSurface {
                        attempts++
                        if(attempts==2) {
                            android.os.Handler(android.os.Looper.getMainLooper()).post {pause();resume()}
                            throw SurfaceException.Rendering("Injected failure followed by hide/show before retry")
                        }
                        return super.createNativeSurface(configuration,width,listener)
                    }
                }
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            assertPainted(scenario,view)
            val surface=RustKeyboardView::class.java.getDeclaredField("surface").apply {isAccessible=true}
            scenario.onActivity {(surface.get(view) as KeyboardSurface).invalidateGraphicsContext()}
            await("The resumed scene is recreated on the existing holder") {var n=0;scenario.onActivity {n=attempts};n>=3}
            assertPainted(scenario,view)
            scenario.onActivity {assertEquals(3,attempts);view.close()}
        }
    }

    @Test fun rendererRetirementCancelsOnlyItsOwnHeldDelete() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView
            val listeners=mutableListOf<SurfaceListener>();val held=mutableListOf<Boolean>()
            scenario.onActivity {activity->
                view=object:RustKeyboardView(activity,onAction={if(it is org.furrysoftwarefoundation.fumokeyboard.core.KeyAction.DeleteHeld)held.add(it.held)}) {
                    override fun createNativeSurface(configuration:SurfaceConfiguration,width:Float,listener:SurfaceListener):KeyboardSurface {
                        listeners.add(listener);return super.createNativeSurface(configuration,width,listener)
                    }
                }
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            assertPainted(scenario,view)
            scenario.onActivity {listeners.first().deleteHeld(true)};instrumentation.waitForIdleSync()
            val surface=RustKeyboardView::class.java.getDeclaredField("surface").apply {isAccessible=true}
            scenario.onActivity {(surface.get(view) as KeyboardSurface).invalidateGraphicsContext()}
            await("Renderer retirement releases the held delete") {var ok=false;scenario.onActivity {ok=listeners.size>=2&&held==listOf(true,false)};ok}
            assertPainted(scenario,view)
            scenario.onActivity {listeners.last().deleteHeld(true)};instrumentation.waitForIdleSync()
            scenario.onActivity {listeners.first().deleteHeld(false)};instrumentation.waitForIdleSync()
            scenario.onActivity {assertEquals(listOf(true,false,true),held);listeners.last().deleteHeld(false)};instrumentation.waitForIdleSync()
            scenario.onActivity {assertEquals(listOf(true,false,true,false),held);view.close()}
        }
    }

    @Test fun unavailableNativeWindowDoesNotBecomeACachedSuccessfulAttachment() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView;var windows=0
            scenario.onActivity {activity->
                view=object:RustKeyboardView(activity) {
                    override fun attachNativeSurface(token:ULong,value:android.view.Surface):Boolean {
                        windows++
                        return if(windows==1)false else super.attachNativeSurface(token,value)
                    }
                }
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            assertPainted(scenario,view)
            scenario.onActivity {assertTrue("A failed acquisition must be attempted again",windows>=2);view.close()}
        }
    }

    @Test fun hiddenStateUpdatesDoNotCreateAnOffscreenRenderer() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val intent=Intent(instrumentation.targetContext,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView;var attempts=0
            scenario.onActivity {activity->
                view=object:RustKeyboardView(activity) {
                    override fun createNativeSurface(configuration:SurfaceConfiguration,width:Float,listener:SurfaceListener):KeyboardSurface {
                        attempts++;return super.createNativeSurface(configuration,width,listener)
                    }
                }
                view.visibility=android.view.View.INVISIBLE
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            instrumentation.waitForIdleSync()
            scenario.onActivity {
                repeat(20){view.render(KeyboardUiState(KeyboardProfile()).copy(heightScale=1f+it*.001f),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)}
                assertEquals("Hidden configuration changes must not allocate native renderers",0,attempts)
                view.visibility=android.view.View.VISIBLE
            }
            assertPainted(scenario,view)
            scenario.onActivity {assertEquals(1,attempts);(view.parent as android.view.View).visibility=android.view.View.INVISIBLE}
            instrumentation.waitForIdleSync()
            scenario.onActivity {(view.parent as android.view.View).visibility=android.view.View.VISIBLE}
            assertPainted(scenario,view)
            scenario.onActivity {assertEquals("Ancestor hide/show reuses the healthy scene",1,attempts);view.close()}
        }
    }

    private fun await(message:String,condition:()->Boolean) {
        val deadline=SystemClock.uptimeMillis()+10_000
        while(SystemClock.uptimeMillis()<deadline){if(condition())return;SystemClock.sleep(20)}
        assertTrue(message,condition())
    }
    private fun assertPainted(scenario:ActivityScenario<KeyboardLayoutActivity>,view:RustKeyboardView) {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        await("Recovered startup produces actual native key pixels") {
            val r=android.graphics.Rect();var ready=false
            scenario.onActivity {
                val origin=IntArray(2);view.getLocationOnScreen(origin)
                r.set(origin[0],origin[1],origin[0]+view.width,origin[1]+view.height)
                ready=view.isShown&&view.debugSurfaceState().let {"token=null" !in it&&"pending=0" in it&&"presented=null" !in it}
            }
            if(!ready||r.width()<100||r.height()<100)return@await false
            val image=instrumentation.uiAutomation.takeScreenshot()?:return@await false
            try {
                if(r.left<0||r.top<0||r.right>image.width||r.bottom>image.height)return@await false
                val values=mutableListOf<Int>()
                for(y in r.top+r.height()/5 until r.bottom-r.height()/5 step 3)
                    for(x in r.left+r.width()/10 until r.right-r.width()/10 step 3) {
                        val c=image.getPixel(x,y);values.add(((c shr 16 and 255)*.2126+(c shr 8 and 255)*.7152+(c and 255)*.0722).toInt())
                    }
                val median=values.sorted()[values.size/2]
                values.count {kotlin.math.abs(it-median)>32}>values.size*.004
            }finally{image.recycle()}
        }
    }

}
