package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class RemoteDestinationTest {
    @Test fun reviewUsesTheExactAuthorityWebViewWillOpen() {
        val stream = "/stream.html?hostId=1&appId=2"
        assertEquals("https://desk.example.org$stream",
            remoteDestination("https://DESK.Example.org:443$stream")?.toString())
        assertEquals("https://127.0.0.1:8443/remote.html",
            remoteDestination("https://127.0.0.1:8443/remote.html")?.toString())
        for (host in listOf("127.1", "010.0.0.1", "0x7f000001", "2130706433", "0x7f.0.0.1",
            "desk.example.org.", "-desk.example.org", "a".repeat(64) + ".example.org")) {
            assertNull(host, remoteDestination("https://$host$stream"))
        }
    }

    @Test fun onlyDedicatedHttpsEndpoints() {
        val host = "https://desktop.example.org:8443"
        val stream = "/stream.html?hostId=0&appId=4294967295"
        assertNotNull(remoteDestination(host + stream))
        assertNotNull(remoteDestination("$host/remote.html"))
        listOf("http://desktop.example.org", "https://me@desktop.example.org",
            "https://appassets.androidplatform.net", "file:///tmp", "https://desktop.example.org:0")
            .forEach { assertNull(remoteDestination(it + stream)) }
        listOf("/remote.html?token=x", "/remote.html#test", "/", "/stream.html",
            "$stream&token=test", stream + "1", "/%72emote.html", "/../remote.html")
            .forEach { assertNull(remoteDestination(host + it)) }
    }
}
