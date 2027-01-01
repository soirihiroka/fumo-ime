package org.furrysoftwarefoundation.fumokeyboard

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class KeyboardTestPanelTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun fieldTypesActionsAndClear() {
        compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Testing & debugging"))
        compose.onNodeWithText("Testing & debugging").performClick()
        val input = compose.onNodeWithTag("keyboard-test-input")
        input.performClick().performTextInput("hello")
        input.assertTextContains("hello")
        compose.onNodeWithText("Done").performClick()
        compose.onNodeWithText("Search").performClick()
        input.assertIsFocused().performImeAction()
        compose.onNodeWithText("Last action: Search").assertExists()
        compose.onNodeWithText("Clear").performClick()
        input.assertTextContains("")
        compose.onNodeWithText("Clear").assertIsNotEnabled()
        compose.onNodeWithText("Plain text").performClick()
        compose.onNodeWithText("Password").performClick()
        input.assertIsFocused()
        input.assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.Password))
        input.performTextInput("test-only")
        compose.onNodeWithText("Password").performClick()
        compose.onNodeWithText("Multiline").performClick()
        input.assertIsFocused().assert(!SemanticsMatcher.keyIsDefined(SemanticsProperties.Password))
        compose.onNodeWithText("Clear").assertIsNotEnabled()
        input.performTextInput("first\nsecond")
        input.assertTextContains("first\nsecond")
    }
}
