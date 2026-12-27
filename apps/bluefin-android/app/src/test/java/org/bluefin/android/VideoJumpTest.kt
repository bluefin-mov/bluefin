package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class VideoJumpTest {
    @Test fun manualDurationsPersistIndependentlyAndAcceptArbitraryWholeSeconds() {
        val values=mutableMapOf<String,String>()
        fun open()=VideoJumpSettings({values[it]},{key,value->values[key]=value})
        val settings=open()
        assertEquals(10L,settings.get(false));assertEquals(10L,settings.get(true))
        for(n in listOf("3","11","240")) {
            assertEquals(n.toLong(),settings.save(false,n))
            assertEquals(n.toLong(),open().get(false));assertEquals(10L,open().get(true))
        }
        assertEquals(11L,settings.save(true,"11"));assertEquals(240L,open().get(false));assertEquals(11L,open().get(true))
        for(bad in listOf("0","-3","1.2","", "9999999999999999999999","1e2")) assertNull(settings.save(false,bad))
        assertEquals(240L,open().get(false))
    }
    @Test fun jumpsClampWithoutOverflowAndDoNotExceedTheTimeline() {
        assertEquals(7000L,VideoJump.position(10000,20000,3,false))
        assertEquals(0L,VideoJump.position(10000,20000,240,false))
        assertEquals(20000L,VideoJump.position(10000,20000,240,true))
        assertEquals(Long.MAX_VALUE,VideoJump.position(Long.MAX_VALUE-2,0,3,true))
    }
    @Test fun previousNeedsAnAdjacentDifferentEpisodeInTheSameSeries() {
        val a=LibraryItem("a","A","Episode",seriesId="series")
        val b=a.copy(id="b",name="B")
        assertEquals(a,preceding(b,listOf(a,b)))
        assertNull(preceding(a,listOf(a,b)))
        assertNull(preceding(b,listOf(a.copy(seriesId="other"),b)))
        assertNull(preceding(b,listOf(b,b)))
        assertNull(preceding(b,listOf(a.copy(type="Movie"),b)))
    }
}
