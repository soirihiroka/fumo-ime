package org.furrysoftwarefoundation.fumokeyboard.ime

/** Reconcile asynchronous preferences with actual framework subtype events.
 * Reading an unchanged system subtype is not a new user choice: many native
 * layouts have no framework subtype, so their previous subtype remains stale. */
internal class KeyboardProfileSelection {
    var bootstrapped = false
        private set
    private var lastFramework: String? = null
    private var requested: String? = null
    private var startupFramework: String? = null
    private var lastSaved: String? = null
    val frameworkProfileId: String? get() = lastFramework

    fun requested(id: String) { requested=id.takeUnless {it==lastSaved} }

    fun frameworkChanged(id: String, enabled: Set<String>): String? {
        if (id==lastFramework) return null
        lastFramework=id
        if (!bootstrapped) {startupFramework=id;return null}
        if (id !in enabled) return null
        requested(id)
        return id
    }

    fun preferences(saved: String, enabled: Set<String>, bootstrapFramework: String?,
        persistedFramework: String? = null, savedHasFrameworkSubtype: Boolean = true): String {
        lastSaved=saved
        if (!bootstrapped) {
            bootstrapped=true
            if(lastFramework==null)lastFramework=bootstrapFramework
            val initial=startupFramework?:bootstrapFramework
            startupFramework=null
            val frameworkChanged=if(persistedFramework!=null) initial!=persistedFramework else savedHasFrameworkSubtype
            if(requested==null && initial!=null && initial in enabled && frameworkChanged) requested=initial
        }
        val pending=requested
        if(pending!=null) {
            if(pending !in enabled) requested=null
            else {
                if(pending==saved)requested=null
                return pending
            }
        }
        return saved
    }
}
