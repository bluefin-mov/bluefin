package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class RemoteDestinationTest {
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
