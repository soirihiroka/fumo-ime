package org.furrysoftwarefoundation.fumokeyboard.ime

import org.furrysoftwarefoundation.fumokeyboard.core.KeyAction
import org.furrysoftwarefoundation.fumokeyboard.core.NativeContact
import org.junit.Assert.*
import org.junit.Test

class OrderedEditorQueueTest {
    private val engine=Any()
    private val host=Any()
    private fun live(token:Int,vararg ids:Int)=KeyAction.NativeInput(token.toULong(),ids.map {NativeContact(it.toULong(),"cumulative",true,false)})
    private fun token(entry:OrderedEditorQueue.Entry<Any>?)=(entry!!.action as KeyAction.NativeInput).token

    @Test fun thousandsOfCumulativeFramesRetainOnlyTheLatestWaitingFrame() {
        val queue=OrderedEditorQueue<Any>();val replaced=mutableListOf<ULong>()
        for(i in 1..10_000)queue.offer(live(i,4),8,engine,host)?.let {replaced+=token(it)}
        assertEquals(1,queue.size);assertEquals(10_000UL,token(queue.poll()))
        assertEquals((1..9_999).map {it.toULong()},replaced)
    }
    @Test fun runningFrameIsNeverReplacedAndLatestPendingFrameFollowsIt() {
        val queue=OrderedEditorQueue<Any>();queue.offer(live(1,1),8,engine,host)
        val running=queue.poll()
        assertNull(queue.offer(live(2,1),8,engine,host))
        assertEquals(2UL,token(queue.offer(live(3,1),8,engine,host)))
        assertEquals(1UL,token(running));assertEquals(3UL,token(queue.poll()))
    }
    @Test fun uiOnlyControlIsABarrierWithoutDelayingOrQueuingTheControl() {
        val queue=OrderedEditorQueue<Any>()
        queue.offer(live(1,1),8,engine,host)
        queue.fence() // e.g. Shift or a toolbar control handled immediately.
        assertNull(queue.offer(live(2,1),8,engine,host))
        assertEquals(2UL,token(queue.offer(live(3,1),8,engine,host)))
        assertEquals(listOf(1UL,3UL),queue.drain().map(::token))
    }
    @Test fun finalCancelAndTypedEventsAreNeverCoalescedAcross() {
        val queue=OrderedEditorQueue<Any>()
        queue.offer(live(1,1),8,engine,host);queue.offer(live(2,1),8,engine,host)
        val final=KeyAction.NativeInput(3UL,listOf(NativeContact(1UL,"final",true,true)))
        queue.offer(final,8,engine,host);queue.offer(KeyAction.CancelSwipe(1UL),8,engine,host)
        queue.offer(KeyAction.Text("x"),8,engine,host);queue.offer(live(4,1),8,engine,host)
        assertEquals(listOf(live(2,1),final,KeyAction.CancelSwipe(1UL),KeyAction.Text("x"),live(4,1)),queue.drain().map {it.action})
    }
    @Test fun contactSetAndMixedContactBoundariesRemainOrdered() {
        val queue=OrderedEditorQueue<Any>()
        val actions=listOf(live(1,1),live(2,1,2),
            KeyAction.NativeInput(3UL,listOf(NativeContact(1UL,"tap",false,false),NativeContact(2UL,"live",true,false))),
            live(4,1,2),KeyAction.NativeInput(5UL,listOf(NativeContact(1UL,"done",true,true),NativeContact(2UL,"live",true,false))),
            live(6,2),KeyAction.NativeInput(7UL),live(8,2),
            KeyAction.NativeInput(9UL,listOf(NativeContact(2UL,"tap",false,true))),live(10,2))
        actions.forEach {assertNull(queue.offer(it,8,engine,host))}
        assertEquals(actions,queue.drain().map {it.action})
    }
    @Test fun contactSetOrderDoesNotChangeTheCumulativeFrameIdentity() {
        val queue=OrderedEditorQueue<Any>();queue.offer(live(1,1,2),8,engine,host)
        assertEquals(1UL,token(queue.offer(live(2,2,1),8,engine,host)))
        assertEquals(2UL,token(queue.poll()))
    }
    @Test fun generationEngineAndNamespaceChangesAreFences() {
        val queue=OrderedEditorQueue<Any>();val secondEngine=Any();val privateQuery=Any()
        queue.offer(live(1,1),8,engine,host);queue.offer(live(2,1),9,engine,host)
        queue.offer(live(3,1),9,secondEngine,host);queue.offer(live(4,1),9,secondEngine,privateQuery)
        assertEquals(listOf(1UL,2UL,3UL,4UL),queue.drain().map(::token))
    }
    @Test fun discreteTypingIsNotCappedAndLifecycleDrainReturnsEveryPendingEntry() {
        val queue=OrderedEditorQueue<Any>()
        for(i in 0..9_999)assertNull(queue.offer(KeyAction.Text(i.toString()),8,engine,host))
        assertEquals(10_000,queue.size)
        assertEquals((0..9_999).map {it.toString()},queue.drain().map {(it.action as KeyAction.Text).text})
        assertNull(queue.poll());assertEquals(0,queue.size)
        assertNull(queue.offer(live(1,1),10,engine,host));assertEquals(1UL,token(queue.poll()))
    }
}
