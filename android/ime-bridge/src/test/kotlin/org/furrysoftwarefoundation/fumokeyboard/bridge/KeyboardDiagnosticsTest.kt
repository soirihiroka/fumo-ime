package org.furrysoftwarefoundation.fumokeyboard.bridge

import org.junit.Assert.*
import org.junit.Test

class KeyboardDiagnosticsTest {
    @Test fun nestedMessagesAndSuppressedErrorsCannotLeakEditorOrClipboardText() {
        val privateText="private typed and clipboard content"
        val root=IllegalArgumentException(privateText)
        val error=IllegalStateException("secret host URI",root)
        error.addSuppressed(RuntimeException(privateText))
        val report=KeyboardDiagnostics.formatFailure("input dispatch",error)
        assertFalse(report.contains(privateText));assertFalse(report.contains("secret host URI"))
        assertTrue(report.contains("IllegalStateException"));assertTrue(report.contains("IllegalArgumentException"))
        assertTrue(report.contains("KeyboardDiagnosticsTest"));assertTrue(report.contains("phase=input dispatch"))
    }
    @Test fun cyclicCausesAndHugeStacksStayBounded() {
        val first=RuntimeException("first");val second=RuntimeException("second",first);first.initCause(second)
        first.stackTrace=Array(1000){StackTraceElement("Example","run","Example.kt",it)}
        val report=KeyboardDiagnostics.formatFailure("startup",first)
        assertEquals(32,report.lineSequence().count {it.contains("at Example.run")})
        assertTrue(report.length<10_000)
    }
    @Test fun repeatedFollowupFailuresCannotEraseTheInitiatingFault() {
        val first=IllegalArgumentException("private initiating input")
        val followup=IllegalStateException("private subsequent input")
        var report=KeyboardDiagnostics.appendRecord("","first failure",first,1)
        report=KeyboardDiagnostics.appendRecord(report,"followup",followup,2)
        val deduplicated=report
        repeat(1000){report=KeyboardDiagnostics.appendRecord(report,"followup",followup,3+it.toLong())}
        assertEquals(deduplicated,report)
        repeat(100){report=KeyboardDiagnostics.appendRecord(report,"phase $it",followup,2000+it.toLong())}
        assertTrue(report.length<=64*1024)
        assertTrue(report.contains("first failure"));assertTrue(report.contains("IllegalArgumentException"))
        assertFalse(report.contains("private initiating input"));assertFalse(report.contains("private subsequent input"))
    }

}
