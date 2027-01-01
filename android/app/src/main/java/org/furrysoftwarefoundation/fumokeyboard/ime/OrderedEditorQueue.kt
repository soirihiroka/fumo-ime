package org.furrysoftwarefoundation.fumokeyboard.ime

import org.furrysoftwarefoundation.fumokeyboard.core.KeyAction

/** Main-thread-owned pending work. A removed/running entry is never replaceable.
 * Cumulative live swipe frames can supersede only their immediately preceding
 * queued frame; discrete input and contact/context changes are ordering fences. */
internal class OrderedEditorQueue<E:Any> {
    class Entry<E:Any>(val action:KeyAction,val generation:Long,val engine:E,val namespace:Any,internal val epoch:Long) {
        internal val slidingContacts:Set<ULong>?=(action as? KeyAction.NativeInput)?.contacts
            ?.takeIf {it.isNotEmpty()&&it.all {contact->contact.sliding&&!contact.finished}}
            ?.let {contacts->contacts.map {it.id}.toSet().takeIf {it.size==contacts.size}}
    }
    private val pending=ArrayDeque<Entry<E>>()
    private var epoch=0L
    val size:Int get()=pending.size
    /** UI-only controls have no decoder job, but still separate live frames. */
    fun fence() {epoch++}

    /** Return the sole superseded entry so its opaque native token can be freed. */
    fun offer(action:KeyAction,generation:Long,engine:E,namespace:Any):Entry<E>? {
        val next=Entry(action,generation,engine,namespace,epoch)
        val previous=pending.lastOrNull()
        val replaced=if(previous!=null&&next.slidingContacts!=null&&
            previous.slidingContacts==next.slidingContacts&&previous.epoch==next.epoch&&previous.generation==next.generation&&
            previous.engine===next.engine&&previous.namespace===next.namespace) pending.removeLast() else null
        pending.addLast(next)
        return replaced
    }
    fun poll():Entry<E>?=pending.removeFirstOrNull()
    fun drain():List<Entry<E>> = pending.toList().also {pending.clear()}
}
