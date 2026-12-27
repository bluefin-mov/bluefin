package org.bluefin.android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class PlayerGuideTest {
    private val item=LibraryItem("a","First","Episode",seriesId="s")
    private val next=item.copy(id="b",name="Second")
    @Test fun adjacentWindowPreservesSeasonBoundariesAndLongRunningSeries() {
        val prior = item.copy(id = "episode-215", seasonId = "one")
        val current = item.copy(seasonId = "two")
        val window = listOf(prior, current, next)
        assertEquals(prior, preceding(current, window))
        assertEquals(next, following(current, window))
        assertNull(preceding(current, listOf(current, next)))
        assertNull(following(current, listOf(prior, current)))
        for (rows in listOf(listOf(prior, current, prior), listOf(prior, current.copy(type = "Movie"), next),
            listOf(prior, current.copy(seriesId = "other"), next), listOf(prior, next))) {
            assertNull(preceding(current, rows))
            assertNull(following(current, rows))
        }
    }
    @Test fun followingRequiresConsecutiveEpisodesOfOneShow() {
        assertEquals(next,following(item,listOf(item,next)))
        assertNull(following(item,listOf(next,item)))
        assertNull(following(item,listOf(item,next.copy(seriesId="other"))))
        assertNull(following(item,listOf(item.copy(type="Movie"),next)))
        assertNull(following(item,listOf(item,item)))
        assertNull(following(item,listOf(item,next.copy(id=""))))
    }
    @Test fun cueTimesBelongToThisEpisodeAndUseMilliseconds() {
        val response=JSONObject("""{"Items":[
            {"ItemId":"a","Type":"Commercial","StartTicks":20000000,"EndTicks":30000000},
            {"ItemId":"a","Type":3,"StartTicks":10000000,"EndTicks":20000000},
            {"ItemId":"b","Type":4,"StartTicks":12345,"EndTicks":40000000},
            {"ItemId":"a","Type":"Intro","StartTicks":30000000,"EndTicks":2}]}""")
        assertEquals(listOf(Cue("Skip recap",1000,2000),Cue("Skip commercial",2000,3000)),cues(item,response))
    }
}
