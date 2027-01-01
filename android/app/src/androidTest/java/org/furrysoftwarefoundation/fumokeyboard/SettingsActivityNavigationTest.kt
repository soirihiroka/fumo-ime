package org.furrysoftwarefoundation.fumokeyboard

import org.furrysoftwarefoundation.fumokeyboard.settings.*
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.espresso.Espresso
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry
import androidx.test.runner.lifecycle.Stage
import kotlinx.coroutines.flow.first
import org.furrysoftwarefoundation.fumokeyboard.core.KeyboardKeys
import org.furrysoftwarefoundation.fumokeyboard.core.ShortcutKey
import org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class SettingsActivityNavigationTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    private fun assertResumed(type: Class<*>) {
        compose.runOnIdle {
            assertTrue(ActivityLifecycleMonitorRegistry.getInstance()
                .getActivitiesInStage(Stage.RESUMED).any { type.isInstance(it) })
        }
    }

    @androidx.test.filters.SdkSuppress(minSdkVersion = 35)
    @Test fun predictiveBackPreviewsCancelsAndCompletesAcrossSettingsActivities() {
        val automation=androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation
        fun shell(command:String)=android.os.ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command)).bufferedReader().use {it.readText().trim()}
        val previous=shell("settings get global enable_back_animation")
        shell("settings put global enable_back_animation 1")
        try {
        compose.onNodeWithText("Sound & vibration").performScrollTo().performClick()
        assertResumed(FeedbackSettingsActivity::class.java)
        val before=requireNotNull(automation.takeScreenshot())
        val width=before.width.toFloat();val y=before.height*.55f
        var down=android.os.SystemClock.uptimeMillis()
        fun event(action:Int,x:Float) {
            val e=android.view.MotionEvent.obtain(down,android.os.SystemClock.uptimeMillis(),action,x,y,0)
            e.source=android.view.InputDevice.SOURCE_TOUCHSCREEN
            try {assertTrue(automation.injectInputEvent(e,true))}finally {e.recycle()}
        }
        fun move(from:Float,to:Float) {for(i in 1..12) {
            android.os.SystemClock.sleep(16);event(android.view.MotionEvent.ACTION_MOVE,from+(to-from)*i/12)
        }}
        try {
            event(android.view.MotionEvent.ACTION_DOWN,1f);move(1f,width*.40f)
            android.os.SystemClock.sleep(200)
            val progress=requireNotNull(automation.takeScreenshot())
            var changed=0;var sampled=0
            for(py in before.height/8 until before.height*7/8 step 8)for(px in before.width/8 until before.width*7/8 step 8) {
                sampled++;if(before.getPixel(px,py)!=progress.getPixel(px,py))changed++
            }
            val directory=java.io.File(compose.activity.getExternalFilesDir(null),"review").apply{mkdirs()}
            java.io.File(directory,"settings-predictive-back-progress.png").outputStream().use {
                progress.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)
            }
            progress.recycle()
            // The activity surface must actually transform; a small edge arrow
            // alone does not establish predictive cross-activity animation.
            assertTrue("Back previews the previous activity",changed>sampled/100)
            move(width*.40f,1f);event(android.view.MotionEvent.ACTION_UP,1f)
            compose.waitForIdle();assertResumed(FeedbackSettingsActivity::class.java)
            down=android.os.SystemClock.uptimeMillis()
            event(android.view.MotionEvent.ACTION_DOWN,1f);move(1f,width*.65f)
            event(android.view.MotionEvent.ACTION_UP,width*.65f)
            compose.waitForIdle();assertResumed(MainActivity::class.java)
        } finally {
            // A completed gesture has no active stream left to cancel.
            runCatching {event(android.view.MotionEvent.ACTION_CANCEL,1f)};before.recycle()
        }
        } finally {
            shell(if(previous=="null")"settings delete global enable_back_animation"else "settings put global enable_back_animation $previous")
        }
    }

    @Test fun tabletLayoutChoicesPersistWithoutChangingThePhoneLandscapePreference() {
        val preferences=org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences(compose.activity)
        val original=kotlinx.coroutines.runBlocking {preferences.settings.first()}
        try {
            compose.onNodeWithText("Appearance").performScrollTo().performClick()
            for ((label,mode) in listOf("Full width" to org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.FULL_WIDTH,
                "Split" to org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.SPLIT,
                "Desktop" to org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.DESKTOP,
                "Automatic" to org.furrysoftwarefoundation.fumokeyboard.core.TabletLayoutMode.AUTO)) {
                compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Tablet layout"))
                compose.onNodeWithText("Tablet layout").assertIsDisplayed()
                compose.onNodeWithText(label).performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick) {it()}
                compose.waitUntil(5_000) {kotlinx.coroutines.runBlocking {preferences.settings.first()}.tabletLayoutMode==mode}
                compose.onNodeWithText(label).assertIsSelected()
                org.junit.Assert.assertEquals(original.splitLandscape,kotlinx.coroutines.runBlocking {preferences.settings.first()}.splitLandscape)
                compose.onNodeWithContentDescription("Back").performClick()
                compose.onNodeWithText("Appearance").performScrollTo().performClick()
                compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Tablet layout"))
                compose.onNodeWithText(label).assertIsSelected()
            }
        } finally {kotlinx.coroutines.runBlocking {preferences.update {current->original.copy(heightRevision=current.heightRevision)}}}
    }

    @Test fun appearanceKeyOptionsPersistAndEmojiSizeCanBeReset() {
        val preferences = KeyboardPreferences(compose.activity)
        fun keys() = runBlocking { preferences.settings.first().keyboardKeys }
        val previous = keys()
        fun click(label: String) {
            compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText(label))
            compose.onNodeWithText(label).performScrollTo().performClick()
        }
        try {
            runBlocking { preferences.update { it.copy(keyboardKeys = KeyboardKeys()) } }
            compose.onNodeWithText("Appearance").performScrollTo().performClick()
            click("Number row")
            click("Language switch key")
            compose.waitUntil(5_000) { keys().shortcut == ShortcutKey.LANGUAGE }
            compose.onNodeWithText("Emoji key").assertIsOff()
            click("Emoji key")
            click("Emoji row on symbols keyboard")
            click("Emoji quick-access row")
            compose.onNodeWithContentDescription("Emoji size").performScrollTo()
                .performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.SetProgress) { it(1.25f) }
            val expected = KeyboardKeys(numberRow = true, emojiRow = true, symbolsEmojiRow = true, emojiScale = 1.25f)
            compose.waitUntil(5_000) { keys() == expected }
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Appearance").performScrollTo().performClick()
            click("Reset size")
            compose.waitUntil(5_000) { keys() == expected.copy(emojiScale = 1f) }
            compose.onNodeWithText("Reset size").assertIsNotEnabled()
        } finally {
            runBlocking { preferences.update { it.copy(keyboardKeys = previous) } }
        }
    }

    @Test fun swipeTrailAppearanceHasPreviewAndPersistsSelections() {
        val preferences=org.furrysoftwarefoundation.fumokeyboard.data.KeyboardPreferences(compose.activity)
        val previous=kotlinx.coroutines.runBlocking {preferences.settings.first()}
        try {
            kotlinx.coroutines.runBlocking {preferences.update {it.copy(swipeTrailHead=true,swipeTrailGlow=false,swipeTrailColor=org.furrysoftwarefoundation.fumokeyboard.core.SwipeTrailColor.BLUE)}}
            org.junit.Assert.assertEquals(org.furrysoftwarefoundation.fumokeyboard.core.SwipeTrailColor.BLUE,
                kotlinx.coroutines.runBlocking {preferences.settings.first()}.swipeTrailColor)
            compose.onNodeWithText("Typing & suggestions").performScrollTo().performClick()
            compose.onAllNodesWithText("Swipe typing").assertCountEquals(1)
            compose.onNodeWithText("Space between swipes").assertDoesNotExist()
            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Appearance").performScrollTo().performClick()
            compose.onNodeWithText("Swipe trail").performScrollTo().assertIsDisplayed()
            compose.onNodeWithText("Minimal").performScrollTo().performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick) {it()}
            compose.waitUntil(5_000) {
                val settings=kotlinx.coroutines.runBlocking {preferences.settings.first()}
                !settings.swipeTrailHead && !settings.swipeTrailGlow
            }
            compose.onNodeWithText("Glow effect").performScrollTo().performClick()
            compose.onNodeWithText("Pink").performScrollTo().performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick) {it()}
            compose.waitUntil(5_000) {kotlinx.coroutines.runBlocking {preferences.settings.first()}.swipeTrailColor==org.furrysoftwarefoundation.fumokeyboard.core.SwipeTrailColor.PINK}
            compose.onNodeWithContentDescription("Swipe trail thickness").performScrollTo()
                .performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.SetProgress) {it(10f)}
            compose.onNodeWithContentDescription("Swipe trail width shrink").performScrollTo()
                .performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.SetProgress) {it(.9f)}
            try {
                compose.waitUntil(5_000) {
                    val settings=kotlinx.coroutines.runBlocking {preferences.settings.first()}
                    !settings.swipeTrailHead && settings.swipeTrailGlow &&
                        settings.swipeTrailColor==org.furrysoftwarefoundation.fumokeyboard.core.SwipeTrailColor.PINK &&
                        kotlin.math.abs(settings.swipeTrailThickness-10f)<.01f && kotlin.math.abs(settings.swipeTrailTaper-.9f)<.01f
                }
            } finally {
                val settings=kotlinx.coroutines.runBlocking {preferences.settings.first()}
                android.util.Log.i("TrailSettingsTest","head=${settings.swipeTrailHead} glow=${settings.swipeTrailGlow} color=${settings.swipeTrailColor} thickness=${settings.swipeTrailThickness} taper=${settings.swipeTrailTaper}")
            }
            compose.waitForIdle()
            compose.onNodeWithText("Minimal").performScrollTo().performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick) {it()}
            compose.waitUntil(5_000) {
                val settings=kotlinx.coroutines.runBlocking {preferences.settings.first()}
                !settings.swipeTrailHead && !settings.swipeTrailGlow && kotlin.math.abs(settings.swipeTrailThickness-10f)<.01f
            }
            compose.onNodeWithText("Swipe trail").performScrollTo()
            compose.waitForIdle()
            val instrumentation=androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
            val directory=java.io.File(instrumentation.targetContext.getExternalFilesDir(null),"review").apply {mkdirs()}
            val bitmap=requireNotNull(instrumentation.uiAutomation.takeScreenshot())
            java.io.File(directory,"swipe-trail-appearance.png").outputStream().use {bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}
            bitmap.recycle()
        } finally {kotlinx.coroutines.runBlocking {preferences.update {current->previous.copy(heightRevision=current.heightRevision)}}}
    }

    @Test fun stickersKeepTheirOwnActivityAndReturnToSettings() {
        val instrumentation=androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
        val automation=instrumentation.uiAutomation
        val directory=java.io.File(compose.activity.filesDir,"stickers").apply {mkdirs()}
        val prefix="ui-sticker-${java.util.UUID.randomUUID()}-"
        val fixtures=mutableListOf<java.io.File>()
        fun nativeNode(label:String):android.view.accessibility.AccessibilityNodeInfo? {
            fun visit(node:android.view.accessibility.AccessibilityNodeInfo):android.view.accessibility.AccessibilityNodeInfo? {
                if(node.contentDescription?.toString()==label||node.text?.toString()==label)return node
                repeat(node.childCount){node.getChild(it)?.let {child->visit(child)?.let {return it}}}
                return null
            }
            return automation.rootInActiveWindow?.let(::visit)
        }
        fun waitNative(label:String):android.view.accessibility.AccessibilityNodeInfo {
            val end=android.os.SystemClock.uptimeMillis()+10_000
            do {nativeNode(label)?.let{return it};android.os.SystemClock.sleep(35)}while(android.os.SystemClock.uptimeMillis()<end)
            throw AssertionError("Missing native sticker control: $label")
        }
        fun touch(node:android.view.accessibility.AccessibilityNodeInfo) {
            val r=android.graphics.Rect().also(node::getBoundsInScreen)
            val down=android.os.SystemClock.uptimeMillis()
            for(action in listOf(android.view.MotionEvent.ACTION_DOWN,android.view.MotionEvent.ACTION_UP)) {
                val e=android.view.MotionEvent.obtain(down,android.os.SystemClock.uptimeMillis(),action,r.exactCenterX(),r.exactCenterY(),0)
                e.source=android.view.InputDevice.SOURCE_TOUCHSCREEN
                try {assertTrue(automation.injectInputEvent(e,true))}finally{e.recycle()}
                if(action==android.view.MotionEvent.ACTION_DOWN)android.os.SystemClock.sleep(35)
            }
        }
        fun assertNativeLibrary() {
            waitNative("Import stickers")
            instrumentation.runOnMainSync {assertTrue(ActivityLifecycleMonitorRegistry.getInstance()
                .getActivitiesInStage(Stage.RESUMED).any {it is StickerLibraryActivity})}
            val r=android.graphics.Rect().also(waitNative("Sticker library")::getBoundsInScreen)
            val screenshot=requireNotNull(automation.takeScreenshot())
            try {
                assertTrue("Library fills the actual viewport",r.height()>screenshot.height*.8)
                val review=java.io.File(compose.activity.getExternalFilesDir(null),"review").apply {mkdirs()}
                java.io.File(review,"native-sticker-library.png").outputStream().use {screenshot.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}
            } finally{screenshot.recycle()}
        }
        try {
            val fixtureTime=System.currentTimeMillis()
            for((index,size) in listOf(128 to 16,16 to 128,64 to 64,128 to 32,32 to 128,96 to 96).withIndex()) {
                val file=java.io.File(directory,"$prefix$index.png");check(file.createNewFile());fixtures+=file
                val bitmap=android.graphics.Bitmap.createBitmap(size.first,size.second,android.graphics.Bitmap.Config.ARGB_8888)
                bitmap.eraseColor(intArrayOf(0xffe64a19.toInt(),0xff00897b.toInt(),0xff3949ab.toInt())[index%3])
                try{file.outputStream().use {bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)}}finally{bitmap.recycle()}
                check(file.setLastModified(fixtureTime+index*1000L))
            }
            compose.onNodeWithText("Stickers").performScrollTo().performClick()
            assertNativeLibrary()
            val target=fixtures.last()
            val index=org.furrysoftwarefoundation.fumokeyboard.data.ImageLibrary(compose.activity).entries().indexOfFirst {it.id==target.name}
            assertTrue(index>=0)
            touch(waitNative("Remove sticker ${index+1}"))
            val end=android.os.SystemClock.uptimeMillis()+5_000
            while(target.exists()&&android.os.SystemClock.uptimeMillis()<end)android.os.SystemClock.sleep(35)
            assertTrue("Visible native remove button removes only the fixture",!target.exists())
            assertTrue(fixtures.dropLast(1).all {it.isFile})
            touch(waitNative("Back"))
            compose.onNodeWithText("Stickers").assertIsDisplayed()
            assertResumed(MainActivity::class.java)
            compose.onNodeWithText("Stickers").performClick()
            assertNativeLibrary()
            Espresso.pressBack()
            compose.onNodeWithText("Stickers").assertIsDisplayed()
            assertResumed(MainActivity::class.java)
        } finally {fixtures.forEach {it.delete()}}
    }

    @Test fun voiceTypingKeepsItsOwnActivityAndReturnsToInputSettings() {
        compose.onNodeWithText("Languages & input").performClick()
        compose.onNodeWithText("Voice typing").performClick()
        compose.onNodeWithText("Processing").assertIsDisplayed()
        assertResumed(SpeechModelsActivity::class.java)
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Keyboards").assertIsDisplayed()
        assertResumed(InputSettingsActivity::class.java)
        compose.onNodeWithText("Voice typing").performClick()
        compose.onNodeWithText("Processing").assertIsDisplayed()
        Espresso.pressBack()
        compose.onNodeWithText("Keyboards").assertIsDisplayed()
        assertResumed(InputSettingsActivity::class.java)
    }
    @Test fun allSubmenusHaveTheirOwnActivities() {
        for ((label, type) in listOf(
            "Languages & input" to InputSettingsActivity::class.java,
            "Typing & suggestions" to TypingSettingsActivity::class.java,
            "Appearance" to AppearanceSettingsActivity::class.java,
            "Sound & vibration" to FeedbackSettingsActivity::class.java,
            "Testing & debugging" to TestingSettingsActivity::class.java,
        )) {
            compose.onNodeWithText(label).performScrollTo().performClick()
            compose.onNodeWithContentDescription("Back").assertIsDisplayed()
            assertResumed(type)
            compose.onNodeWithContentDescription("Back").performClick()
            assertResumed(MainActivity::class.java)
        }
    }

    @Test fun keyboardLayoutBackReturnsThroughLanguagePicker() {
        compose.onNodeWithText("Languages & input").performClick()
        compose.onNodeWithText("Keyboards").performClick()
        assertResumed(KeyboardsActivity::class.java)
        compose.onNodeWithText("Add keyboard").performClick()
        assertResumed(KeyboardSetupActivity::class.java)
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("中文（简体）"))
        compose.onNodeWithText("中文（简体）").performClick()
        compose.onNodeWithText("Done").assertIsDisplayed()
        assertResumed(KeyboardLayoutActivity::class.java)
        Espresso.pressBack()
        assertResumed(KeyboardSetupActivity::class.java)
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Choose a language"))
        compose.onNodeWithText("Choose a language").assertIsDisplayed()
        Espresso.pressBack()
        compose.onNodeWithText("Keyboards").assertIsDisplayed()
        assertResumed(KeyboardsActivity::class.java)
    }

}
