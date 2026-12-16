package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class GpuiPublicReadTest {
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
