package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class GpuiPublicReadTest {
    @Test fun coversCannotBeRedirectedToAnArbitraryFileOrHost() {
        val request = """public:42:{"operation":"freeLibraryCover","sourceId":"gutenberg","enabled":true,"freeLibrariesEnabled":true,"itemId":"ebook-11"}"""
        assertNotNull(GpuiPublicRead.parse(request))
        val archive = request.replace("gutenberg", "internet-archive").replace("ebook-11", "archive-work.1")
        assertNotNull(GpuiPublicRead.parse(archive))
        for (bad in listOf(request.replace("true", "1"), request.replace("true", "false"),
            request.replace("ebook-11", "ebook-11?value"), request.replace("ebook-11", "ebook-02"),
            archive.replace("work.1", "."), archive.replace("work.1", "../work"), archive.replace("work.1", "work:123"),
            archive.replace("work.1", "http://localhost"), request.replace("gutenberg", "other"))) {
            assertNull(GpuiPublicRead.parse(bad))
        }
    }

    @Test fun onlyScopedAnonymousRequestsCanUseThePort() {
        val request = """public:42:{"operation":"freeLibraryBrowse","sourceId":"internet-archive","archiveShelf":"books","archiveTopic":"science fiction"}"""
        assertEquals("42", GpuiPublicRead.parse(request)?.id)
        for (bad in listOf(request.replace("42", "-1"), request.replace("freeLibraryBrowse", "signIn"),
            request.replace("internet-archive", "other"), request.replace("archiveTopic", "server"),
            request.replace("archiveTopic", "token"), request.replace("archiveTopic", "session"),
            request.replace("archiveTopic", "deviceId"), request + " ".repeat(16384))) {
            assertNull(GpuiPublicRead.parse(bad))
        }
        assertNotNull(GpuiPublicRead.parse("""public:3:{"operation":"publicLiveGuide","channelIds":["a"]}"""))
        assertNull(GpuiPublicRead.parse("""public:3:{"operation":"externalSourceInspect","source":{}}"""))
    }
}
