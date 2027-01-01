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
    @Test fun directoryBrowseAcceptsTheGpuiPreferredCountryAndVerificationOptions() {
        // channels.rs adds the suggested region without a signed-in library.
        // The Rust directory parser is the authority for option values.
        val fields = org.json.JSONObject().put("providerId", "iptv-org")
            .put("enabled", true).put("freeTVEnabled", true).put("country", "unselected")
            .put("preferredCountry", "US").put("extraChecks", 7).put("query", "")
        val copy = freeLibraryRequestFields("publicLiveDirectoryBrowse", fields)
        assertEquals("US", copy.getString("preferredCountry"))
        assertEquals(7, copy.getInt("extraChecks"))
        val request = org.json.JSONObject(fields.toString()).put("operation", "publicLiveDirectoryBrowse")
        assertNotNull(GpuiPublicRead.parse("public:42:$request"))
    }

    @Test fun directoryPlanAcceptsVerificationOptionsWithoutExpandingThePublicBoundary() {
        val fields = org.json.JSONObject().put("providerId", "iptv-org")
            .put("enabled", true).put("freeTVEnabled", true).put("country", "US")
            .put("channelId", "public-live-iptv-111111111111111111111111").put("extraChecks", 3)
        assertEquals(3, freeLibraryRequestFields("publicLiveDirectoryPlan", fields).getInt("extraChecks"))
        val request = org.json.JSONObject(fields.toString()).put("operation", "publicLiveDirectoryPlan")
        assertNotNull(GpuiPublicRead.parse("public:42:$request"))
        for (field in listOf("preferredCountry", "query", "cursor", "token", "account", "server", "streamUrl", "relayAllowlist")) {
            val expanded = org.json.JSONObject(request.toString()).put(field, "unexpected")
            assertNull("Unexpected field $field", GpuiPublicRead.parse("public:42:$expanded"))
        }
        val browse = org.json.JSONObject().put("operation", "publicLiveDirectoryBrowse")
            .put("providerId", "iptv-org").put("enabled", true).put("freeTVEnabled", true)
            .put("country", "unselected").put("preferredCountry", "US").put("extraChecks", 7)
        for (field in listOf("token", "account", "server", "streamUrl", "relayAllowlist", "channelId")) {
            val expanded = org.json.JSONObject(browse.toString()).put(field, "unexpected")
            assertNull("Unexpected browse field $field", GpuiPublicRead.parse("public:42:$expanded"))
        }
    }

}
