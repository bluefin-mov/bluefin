package org.bluefin.android

import java.net.URI
import java.security.MessageDigest
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class GpuiGamesTest {
    private val address="https://games.example.org/games.bluefin-games"
    private val hash=MessageDigest.getInstance("SHA-256").digest(byteArrayOf(0x12,0)).joinToString(""){"%02x".format(it)}
    private fun manifest(url:String="demo.ch8",digest:String=hash):ByteArray = """{"version":1,"games":[{"title":"Homebrew","url":"$url","sha256":"$digest"}]}""".toByteArray()
    @Test fun superChipUsesASeparateProfileAndBoundedInput() {
        for (file in listOf("test.sc8", "test.SCH8")) {
            val entry = gpuiGamePlan(URI(address), manifest(file)).single()
            assertEquals("schip", entry.kind)
            assertEquals(3584, entry.limit)
            assertTrue(gpuiGameFile(file, 3584))
            assertFalse(gpuiGameFile(file, 3585))
        }
        assertEquals(hash, gameDigest(byteArrayOf(0x12, 0)))
        assertNotEquals(gameDigest(address.toByteArray()), gameDigest((address + "2").toByteArray()))
        assertThrows(Exception::class.java) { gpuiGamePlan(URI(address), manifest("demo.sc8.exe")) }
    }
    @Test fun addressesRequireHttpsWithoutAmbientCredentials() {
        assertNotNull(gpuiGameSourceAddress(address))
        assertNotNull(gpuiGameSourceAddress("https://library.local:8443/games.bluefin-games"))
        for(value in listOf("http://games.example.org/list","https://a:b@games.example.org/list","https://games.example.org/list?token=private","https://games.example.org/list#private","javascript:alert(1)","https://games.example.org/ bad","https:\\games.example.org/list"))assertNull(value,gpuiGameSourceAddress(value))
    }
    @Test fun planResolvesRelativeFilesAndKeepsTheApprovedHostAndFormat() {
        val entry=gpuiGamePlan(URI(address),manifest()).single()
        assertEquals("chip",entry.kind);assertEquals(3584,entry.limit);assertEquals(URI("https://games.example.org/demo.ch8"),entry.uri)
        assertEquals("handheld",gpuiGamePlan(URI(address),manifest("original.gbc")).single().kind)
        for(path in listOf("https://elsewhere.example.org/a.ch8","https://games.example.org:444/a.ch8","demo.exe","demo.ch8?token=private"))assertThrows(Exception::class.java){gpuiGamePlan(URI(address),manifest(path))}
        assertThrows(Exception::class.java){gpuiGamePlan(URI(address),manifest(digest="A".repeat(64)))}
        val twice=JSONObject(manifest().toString(Charsets.UTF_8));twice.getJSONArray("games").put(twice.getJSONArray("games").get(0))
        assertEquals(1,gpuiGamePlan(URI(address),twice.toString().toByteArray()).size)
    }
    @Test fun exportedMazesRequireReachableGoalsAndContainOnlyData() {
        val level="""{"version":1,"kind":"bluefin-maze","title":"Pier walk","rows":["S...#..*","###.#.#.","....#.#.","*####.#.","......#.","##.####.","...*....","#######E"]}"""
        assertTrue(gpuiGameLevel(level))
        assertFalse(gpuiGameLevel(level.replace("S...#..*","S####..*")))
        assertFalse(gpuiGameLevel(level.replace("Pier walk","bad\\nname")))
        assertFalse(gpuiGameLevel(level.replace("\"version\":1","\"version\":1,\"script\":\"run\"")))
        assertFalse(gpuiGameLevel(" ".repeat(4097)))
    }
    @Test fun privatePortBridgeIsBoundToTheCurrentDocumentWithoutChangingNetworkPolicy() {
        val policy=GpuiWebPolicy("")
        val document=GpuiDocument("<script type=\"module\">await import('./bluefin_gpui.js')</script>","",policy)
        assertTrue(document.html.contains("window.bluefinGames="))
        assertTrue(document.html.contains("message.source !== null"))
        assertTrue(document.html.contains("message.ports.length !== 1"))
        assertFalse(document.csp.contains("connect-src https:"))
    }
}
