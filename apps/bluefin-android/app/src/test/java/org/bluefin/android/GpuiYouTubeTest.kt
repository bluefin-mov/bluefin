package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class GpuiYouTubeTest {
    private val base = "https://www.youtube.com/"

    @Test fun playerAndAccountRoutesRequireCompleteCanonicalLinks() {
        for (path in listOf("feed/subscriptions", "feed/you", "feed/history", "paid_memberships"))
            assertEquals(GpuiYouTubeRoute.ACCOUNT, gpuiYouTubeRoute(base + path))
        for (path in listOf("watch?v=abcdefghijk", "watch?v=sdqmf-ZuWJ4&t=62s"))
            assertEquals(GpuiYouTubeRoute.WATCH, gpuiYouTubeRoute(base + path))
        for (path in listOf("", "playlist?list=PLC77007E23FF423C6", "channel/UCLA_DiR1FfKNvjuUpBHmylQ", "@caf%C3%A9",
            "results?search_query=C%2B%2B%20tutorials"))
            assertEquals(path, GpuiYouTubeRoute.PAGE, gpuiYouTubeRoute(base + path))
        for (path in listOf("watch?v=sdqmf-ZuWJ4&v=abcdefghijk", "watch?v=abcdefghijk&t=2147483648s",
            "watch?v=a", "playlist?list=WL", "feed/subscriptions?next=evil", "watch?v=abcdefghijk#x",
            "results?search_query=test&redirect=bad", "results?search_query=hello%00", "@a%2Fb", "@.invalid"))
            assertNull(path, gpuiYouTubeRoute(base + path))
        for (origin in listOf("http://www.youtube.com/", "https://user@www.youtube.com/", "https://www.youtube.com.other.org/",
            "https://www.youtube.com:443/", "intent://www.youtube.com/"))
            assertNull(origin, gpuiYouTubeRoute(origin + "feed/you"))
    }

    @Test fun guestFeedIsBoundToTheReviewedChannelAndReturnsMetadataOnly() {
        val channel = "UCLA_DiR1FfKNvjuUpBHmylQ"
        val entry = """<entry><yt:videoId>sdqmf-ZuWJ4</yt:videoId><yt:channelId>$channel</yt:channelId>
            <title>Sky &amp; Space</title><author><name>NASA</name></author>
            <link href="https://ignored.invalid/" /></entry>"""
        val xml = """<feed xmlns="http://www.w3.org/2005/Atom" xmlns:yt="http://www.youtube.com/xml/schemas/2015">
            $entry$entry</feed>"""
        fun parse(value: String) = GpuiYouTubeHighlights.parse("Science", channel, value.toByteArray())
        val row = parse(xml).single()
        assertEquals("Sky & Space", row.getString("title"))
        assertEquals("NASA", row.getString("channel"))
        assertEquals(setOf("id", "title", "channel", "topic"), row.keys().asSequence().toSet())
        assertTrue(parse(xml.replace(channel, "other")).isEmpty())
        assertTrue(parse(xml.replace("sdqmf-ZuWJ4", "../bad/path")).isEmpty())
        assertTrue(parse("<!DOCTYPE feed>$xml").isEmpty())
        assertTrue(parse("x".repeat(1_048_577)).isEmpty())
    }
}
