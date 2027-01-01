package org.furrysoftwarefoundation.fumokeyboard.bridge

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import android.util.AtomicFile
import java.io.File
import java.util.Collections
import java.util.IdentityHashMap

/** Local, bounded diagnostics. Never store exception messages or editor data. */
object KeyboardDiagnostics {
    private const val LIMIT=64*1024
    private fun file(context:Context)=File(context.createDeviceProtectedStorageContext().noBackupFilesDir,"keyboard-failures.log")

    internal fun formatFailure(phase:String,error:Throwable):String=buildString {
        append("phase=").append(phase).append('\n')
        val seen=Collections.newSetFromMap(IdentityHashMap<Throwable,Boolean>())
        var cause:Throwable?=error
        repeat(5) {
            val current=cause?:return@buildString
            if(!seen.add(current))return@buildString
            append(current.javaClass.name).append('\n')
            current.stackTrace.take(32).forEach {append("  at ").append(it).append('\n')}
            cause=current.cause
        }
    }

    internal fun appendRecord(old:String,phase:String,error:Throwable,time:Long):String {
        val frames=formatFailure(phase,error)
        if(old.endsWith(frames))return old
        val combined=old+"\ntime=$time\n"+frames
        if(combined.length<=LIMIT)return combined
        // Keep the initiating fault as well as recent failures. Repeated
        // poisoned-engine errors must not erase the original exception.
        val marker="\n[intermediate diagnostic entries omitted]\n"
        val first=old.take(8192)
        return first+marker+combined.takeLast(LIMIT-first.length-marker.length)
    }

    @Synchronized fun record(context:Context,phase:String,error:Throwable) {
        // Recording must never replace the original failure or prevent Android
        // from delivering its usual crash handling when a failure is fatal.
        runCatching {
            val target=file(context);target.parentFile?.mkdirs()
            val atomic=AtomicFile(target)
            val old=runCatching {atomic.openRead().bufferedReader().use {it.readText()}}.getOrDefault("")
            val next=appendRecord(old,phase,error,System.currentTimeMillis())
            val stream=atomic.startWrite()
            try {stream.write(next.toByteArray(Charsets.UTF_8));atomic.finishWrite(stream)}
            catch(failure:Throwable){atomic.failWrite(stream);throw failure}
        }
    }

    fun report(context:Context):String=buildString {
        val info=context.packageManager.getPackageInfo(context.packageName,0)
        append("FUMO Keyboard diagnostics\n")
        append("App: ").append(info.versionName).append(" (").append(info.longVersionCode).append(")\n")
        append("Device: ").append(Build.MANUFACTURER).append(' ').append(Build.MODEL).append('\n')
        append("Android: ").append(Build.VERSION.RELEASE).append(" / API ").append(Build.VERSION.SDK_INT).append('\n')
        append("ABIs: ").append(Build.SUPPORTED_ABIS.joinToString()).append('\n')
        append("Contains failure classes and stack frames; no exception messages, typed text, clipboard or dictionaries.\n")
        append("\nRecent abnormal process exits:\n")
        runCatching {
            context.getSystemService(ActivityManager::class.java).getHistoricalProcessExitReasons(context.packageName,0,16)
                .filter {it.reason in setOf(ApplicationExitInfo.REASON_CRASH,ApplicationExitInfo.REASON_CRASH_NATIVE,
                    ApplicationExitInfo.REASON_ANR,ApplicationExitInfo.REASON_LOW_MEMORY,ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE)}
                .take(8).forEach {append("time=${it.timestamp} process=${it.processName} reason=${it.reason} status=${it.status} pss=${it.pss} rss=${it.rss}\n")}
        }
        append("\nLocal failure frames:\n")
        append(runCatching {AtomicFile(file(context)).openRead().bufferedReader().use {it.readText()}}.getOrDefault("No recorded failures.\n"))
    }
}
