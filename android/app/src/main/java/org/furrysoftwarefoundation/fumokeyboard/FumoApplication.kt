package org.furrysoftwarefoundation.fumokeyboard

import android.app.Application
import android.content.Context
import android.system.Os

/** Process-wide privacy configuration, including the isolated speech workers. */
class FumoApplication : Application() {
    override fun attachBaseContext(base: Context) {
        // Application attachment precedes ContentProviders and service creation.
        // ORT reads this switch during initialization, so set it before any
        // native runtime can be loaded by a provider, gesture, or speech worker.
        Os.setenv("ORT_DISABLE_TELEMETRY", "1", true)
        super.attachBaseContext(base)
        val previous=Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler {thread,error->
            try {org.furrysoftwarefoundation.fumokeyboard.bridge.KeyboardDiagnostics.record(base,"uncaught process exception",error)}
            finally {
                if(previous!=null)previous.uncaughtException(thread,error) else kotlin.system.exitProcess(10)
            }
        }
    }
}
