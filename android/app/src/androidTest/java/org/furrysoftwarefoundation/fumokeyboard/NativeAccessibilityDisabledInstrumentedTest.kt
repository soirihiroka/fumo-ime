package org.furrysoftwarefoundation.fumokeyboard

import android.content.Intent
import android.content.res.Configuration
import android.os.SystemClock
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardProfile
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardUiState
import org.furrysoftwarefoundation.fumokeyboard.settings.KeyboardLayoutActivity
import org.junit.Assert.*
import org.junit.Assume.assumeFalse
import org.junit.Test
import uniffi.ime_render.SurfaceMode

/** Run separately from accessibility-driven UI tests. Acquiring ordinary
 * UiAutomation enables accessibility and masks the post-update crash. */
class NativeAccessibilityDisabledInstrumentedTest {
    @Test fun attachedKeyboardConfigurationChangesWorkWithAccessibilityOff() {
        val instrumentation=InstrumentationRegistry.getInstrumentation()
        val context=instrumentation.targetContext
        val accessibility=context.getSystemService(AccessibilityManager::class.java)
        assumeFalse("Preserve any user-enabled accessibility service",accessibility.isEnabled)
        val intent=Intent(context,KeyboardLayoutActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("keyboard_locale","en_US")
        ActivityScenario.launch<KeyboardLayoutActivity>(intent).use {scenario->
            lateinit var view:RustKeyboardView
            scenario.onActivity {activity->
                view=RustKeyboardView(activity)
                view.render(KeyboardUiState(KeyboardProfile()),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                activity.setContentView(view,ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            fun awaitPresented() {
                val end=SystemClock.uptimeMillis()+10_000
                var ready=false
                while(!ready&&SystemClock.uptimeMillis()<end) {
                    scenario.onActivity {ready=view.isShown&&view.debugSurfaceState().let {"presented=null" !in it&&"token=null" !in it&&"pending=0" in it}}
                    if(!ready)SystemClock.sleep(20)
                }
                assertTrue("Native keyboard remains attached and presents frames",ready)
            }
            var failure:Throwable?=null
            try {
                awaitPresented()
                scenario.onActivity {
                    assertFalse("The regression must exercise accessibility off",accessibility.isEnabled)
                    try {
                        repeat(12) {index->
                            view.dispatchConfigurationChanged(Configuration(view.resources.configuration).apply {fontScale+=.01f*(index+1)})
                        }
                        view.render(KeyboardUiState(KeyboardProfile()).copy(heightScale=1.05f),surfaceMode=SurfaceMode.LAYOUT_PREVIEW)
                    }catch(error:Throwable){failure=error}
                }
                assertNull("Configuration dispatch must not throw: $failure",failure)
                awaitPresented()
                assertFalse("This test must never enable accessibility",accessibility.isEnabled)
            }finally {scenario.onActivity {view.close()}}
        }
    }
}
