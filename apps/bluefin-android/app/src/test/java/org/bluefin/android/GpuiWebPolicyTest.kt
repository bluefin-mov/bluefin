package org.bluefin.android

import android.view.KeyEvent
import java.security.MessageDigest
import java.util.Base64
import org.json.JSONObject
import org.json.JSONTokener
import org.junit.Assert.*
import org.junit.Test

class GpuiWebPolicyTest {
    private val policy = GpuiWebPolicy("")
    private val local = "https://appassets.androidplatform.net"

    @Test fun entryAndModulesAreExactAndFrameBound() {
        assertEquals("$local/gpui/index.html", policy.entry)
        assertEquals(GpuiRoute.INDEX, policy.route(policy.entry, "GET", true))
        assertEquals(GpuiRoute.DENY, policy.route(policy.entry, "GET", false))
        for (route in listOf(GpuiRoute.MODULE, GpuiRoute.WASM)) {
            val url = "$local/gpui/" + route.file
            assertEquals(route, policy.route(url, "GET", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "POST", false))
        }
        assertEquals("application/wasm", GpuiRoute.WASM.mime)
        assertEquals("text/javascript", GpuiRoute.MODULE.mime)
    }

    @Test fun connectAcceptsOnlyAnEmptySignalFromTheCurrentPackagedPage() {
        val configured = GpuiWebPolicy("https://public.bluefin.org:443/")
        for (host in listOf(policy, configured)) {
            assertTrue(host.acceptsConnect(host.entry, "", false))
            assertFalse(host.acceptsConnect(host.entry, "", true))
            for (payload in listOf(null, " ", "connect", "{}", "bluefin://connect/code")) {
                assertFalse(host.acceptsConnect(host.entry, payload, false))
            }
            for (other in listOf(null, "about:blank", host.origin, host.worker, host.entry + "?a", host.entry + "#b",
                host.origin + ".other.org/gpui/index.html", host.entry.replace("https:", "http:"))) {
                assertFalse(host.acceptsConnect(other, "", false))
            }
        }
        assertFalse(policy.acceptsConnect(configured.entry, "", false))
        assertFalse(configured.acceptsConnect(policy.entry, "", false))
    }

    @Test fun connectBindingIsScopedToTheTopDocumentBeforeRustStarts() {
        val index = """<script type="module">await import('./bluefin_gpui.js')</script>"""
        for (host in listOf(policy, GpuiWebPolicy("https://public.bluefin.org"))) {
            val document = GpuiDocument(index, "", host)
            val prefix = document.html.substringBefore("await import")
            assertTrue("window === window.top && location.href === '${host.entry}'" in prefix)
            assertTrue("dataset.bluefinAndroid = 'true'" in prefix)
            assertTrue("window.addEventListener('bluefin-connect'" in prefix)
            assertTrue("port.postMessage('')" in prefix)
            assertTrue("frame-src 'none';" in document.csp)
            assertTrue("frame-ancestors 'none';" in document.csp)
        }
    }

    @Test fun arbitraryLocalPathsAndLookalikeOriginsNeverReachDiskOrNetwork() {
        for (url in listOf(
            "$local/gpui/../legal/first-party/LICENSE", "$local/gpui/%2e%2e/secret", "$local/gpui/font-notices.txt",
            "$local/gpui/bluefin_gpui.js?version=1", "$local/gpui/bluefin_gpui_bg.wasm#x", "$local.evil.org/gpui/index.html",
            "$local@other.org/gpui/index.html", "https://name@appassets.androidplatform.net/gpui/index.html",
            "file:///android_asset/gpui/index.html", "content://org.bluefin.android/secret",
            "javascript:alert(1)", "data:text/html,foo", "http://127.0.0.1/")) {
            for (main in listOf(true, false)) assertEquals(url, GpuiRoute.DENY, policy.route(url, "GET", main))
        }
    }

    @Test fun generatedImportsKeepTheirRelativePathsAndCannotEscapeTheBundle() {
        val base = "$local/gpui/"
        val packagePath = "snippets/bluefin-universal-198e9201e2dda57b/"
        for (file in listOf("media-worker.js", packagePath + "inline0.js", packagePath + "web-player.js")) {
            val route = policy.route(base + file, "GET", false)
            assertEquals(file, route.file)
            assertEquals("text/javascript", route.mime)
            assertEquals(GpuiRoute.DENY, policy.route(base + file, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(base + file, "POST", false))
        }
        for (bad in listOf("media-worker.js?a", "snippets/inline0.js", "snippets/other/inline0.js",
            packagePath + "../web-player.js", packagePath + "web-player.js.map",
            packagePath + "%2e%2e%2fsecret.js", packagePath + "nested/helper.js")) {
            assertEquals(GpuiRoute.DENY, policy.route(base + bad, "GET", false))
        }
    }

    @Test fun onlyTheBundledWorkerCanBeRegisteredOnTheHost() {
        val worker = "$local/gpui/media-worker.js"
        assertEquals(GpuiRoute.WORKER, policy.workerRoute(worker, "GET"))
        assertEquals(GpuiRoute.DENY, policy.workerRoute(worker, "POST"))
        assertEquals(GpuiRoute.DENY, policy.workerRoute(worker + "?v=2", "GET"))
        assertEquals(GpuiRoute.DENY, policy.workerRoute("$local/other.js", "GET"))
        assertNull(policy.workerRoute("https://www.youtube.com/sw.js", "GET"))
        assertTrue("worker-src $worker;" in policy.contentPolicy("module"))
    }

    @Test fun publicServiceIsAnExplicitExactSameOriginPost() {
        val read = "/Bluefin/Public/v1/read"
        for (invalid in listOf("", local, "https://user@media.org", "http://media.org", "https://media.org:8080",
            "https://media.org/private", "https://media.org/?token=x", "https://127.0.0.1", "https://nas.local")) {
            val offline = GpuiWebPolicy(invalid)
            assertEquals(policy.entry, offline.entry)
            assertEquals(GpuiRoute.DENY, offline.route(local + read, "POST", false))
        }
        val enabled = GpuiWebPolicy("https://public.bluefin.org:443/")
        val url = "https://public.bluefin.org$read"
        assertEquals("https://public.bluefin.org/gpui/index.html", enabled.entry)
        assertEquals(GpuiRoute.NETWORK, enabled.route(url, "POST", false))
        assertEquals(GpuiRoute.DENY, enabled.route(url, "POST", true))
        assertEquals(GpuiRoute.DENY, enabled.route(url, "GET", false))
        assertEquals(GpuiRoute.DENY, enabled.route(url + "?query", "POST", false))
        assertEquals(GpuiRoute.DENY, enabled.route("https://other.org$read", "POST", false))
        assertEquals(GpuiRoute.DENY, enabled.route(policy.entry, "GET", true))
        for (header in listOf("AUTHORIZATION", "Cookie", "x-emby-token", "X-MediaBrowser-Token", "X-Api-Key")) {
            assertEquals(GpuiRoute.DENY, enabled.route(url, "POST", false, setOf(header)))
            assertEquals(GpuiRoute.DENY, enabled.route("https://archive.org/download/book/1.mp3", "GET", false, setOf(header)))
        }
    }

    @Test fun onlyReviewedMediaAndExplicitPublisherHandoffsLeaveTheApp() {
        for (url in listOf("https://video.blender.org/object-storage/web_videos/movie.mp4",
            "https://stream.radioparadise.com/aac-320", "https://streams.prd.commavservices.eu/live/ebs/index.m3u8",
            "https://archive.org/download/edition/one.mp3")) {
            assertEquals(GpuiRoute.NETWORK, policy.route(url, "GET", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "POST", false))
        }
        val publisher = "https://www.gutenberg.org/ebooks/1342"
        assertTrue(policy.publisher(publisher, true, true))
        assertTrue(policy.publisher("https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1400037", true, true))
        assertFalse(policy.publisher(publisher, true, false))
        assertFalse(policy.publisher(publisher, false, true))
        assertEquals(GpuiRoute.DENY, policy.route(publisher, "GET", false))
        for (url in listOf("https://video.blender.org.unreviewed.org/watch", "https://user@archive.org/details/work",
            "http://archive.org/details/work", "https://archive.org:1234/download/work",
            "https://archive.org/download/work?token=secret", "https://archive.org/details/work?x-emby-token=secret",
            "https://archive.org/details/work?anything=secret", "intent://archive.org/", policy.entry)) {
            assertFalse(policy.publisher(url, true, true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", false))
        }
    }

    @Test fun nativeOptOutsAndRemovalsAreSeededWithoutPrivateSources() {
        val access = FreeLibraryAccess(false, setOf("blender", "custom-private"), "unselected",
            removedItems = setOf("blender/sample-bunny", "custom-private/hidden"))
        val seed = gpuiSourceSeed(access, false)
        assertFalse("private" in seed)
        assertTrue("'bluefin.freeTV.enabled', 'false'" in seed)
        val prefs = JSONObject(JSONTokener(seed.substringAfter("'bluefin.freeLibraries.v1', ")).nextValue() as String)
        assertFalse(prefs.getBoolean("enabled"))
        assertFalse(prefs.getJSONObject("sourceOverrides").getBoolean("blender"))
        assertTrue(prefs.getJSONObject("sourceOverrides").getBoolean("loc"))
        assertEquals("unselected", prefs.getString("country"))
        assertEquals("blender|sample-bunny", prefs.getJSONArray("removedItemIds").getString(0))
        val tooMany = access.copy(removedItems = (1..2001).map { "loc/loc-$it" }.toSet())
        assertThrows(IllegalArgumentException::class.java) { gpuiSourceSeed(tooMany, true) }
    }

    @Test fun tvLayoutOnlyComesFromThePackagedDocumentAndIsCoveredByItsScriptPolicy() {
        val html = """<script type="module">await import('./bluefin_gpui.js')</script>"""
        val tv = GpuiDocument(html,"",policy,television = true)
        val phone = GpuiDocument(html,"",policy)
        assertTrue(tv.html.contains("dataset.bluefinTv = 'true'"))
        assertFalse(phone.html.contains("bluefinTv"))
        assertFalse(tv.csp == phone.csp)
    }

    @Test fun scriptHashCoversTheExactModuleAndNoNetworkScriptSourceIsAdded() {
        val index = "<script type=\"module\">\r\nawait import('./bluefin_gpui.js')\r\n</script>"
        val seed = gpuiSourceSeed(FreeLibraryAccess(true, emptySet(), "US"), true)
        val document = GpuiDocument(index, seed, policy)
        val module = document.html.substringAfter("<script type=\"module\">").substringBefore("</script>")
        assertTrue(module.startsWith(seed))
        val hash = Base64.getEncoder().encodeToString(MessageDigest.getInstance("SHA-256").digest(module.toByteArray()))
        assertTrue("script-src 'self' 'wasm-unsafe-eval' 'sha256-$hash';" in document.csp)
        assertTrue("connect-src 'self' https://video.blender.org/lazy-static/thumbnails/;" in document.csp)
        assertTrue("default-src 'none';" in document.csp)
        assertThrows(IllegalArgumentException::class.java) { GpuiDocument("<html/>", seed, policy) }
    }

    @Test fun remoteSelectionAndMenuUseTheExistingRustKeyboardActions() {
        assertEquals(KeyEvent.KEYCODE_ENTER, gpuiRemoteKey(KeyEvent.KEYCODE_DPAD_CENTER))
        assertEquals(KeyEvent.KEYCODE_ENTER, gpuiRemoteKey(KeyEvent.KEYCODE_BUTTON_A))
        assertEquals(KeyEvent.KEYCODE_TAB, gpuiRemoteKey(KeyEvent.KEYCODE_MENU))
        assertEquals(KeyEvent.KEYCODE_SLASH, gpuiRemoteKey(KeyEvent.KEYCODE_SEARCH))
        for (key in listOf(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN)) assertEquals(key, gpuiRemoteKey(key))
        for (key in listOf(KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_A))
            assertNull(gpuiRemoteKey(key))
    }
}
