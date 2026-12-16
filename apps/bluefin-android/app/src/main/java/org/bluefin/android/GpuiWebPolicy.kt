package org.bluefin.android

import java.net.URI
import java.security.MessageDigest
import java.util.Base64
import org.json.JSONArray
import org.json.JSONObject

private const val ASSETS_ORIGIN = "https://appassets.androidplatform.net"

// Media elements use these hosts. Fetch also accepts Blender's public thumbnail path. The Rust catalog
// still owns the item, country, source and exact stream selection.
private val mediaHosts = setOf(
    "video.blender.org", "test-streams.mux.dev", "www.peach.themazzone.com",
    "incompetech.com", "ccmixter.org", "archive.org", "www.archive.org", "tile.loc.gov",
    "d34w7g4gy10iej.cloudfront.net", "streams.prd.commavservices.eu", "stream.radioparadise.com"
)
private val publisherHosts = freeLibrarySourceIds.flatMap(::sourceHosts).toSet() +
    setOf("audiovisual.ec.europa.eu", "radioparadise.com")

internal class GpuiRoute private constructor(val file: String = "", val mime: String = "") {
    companion object {
        val INDEX = GpuiRoute("index.html", "text/html")
        val MODULE = GpuiRoute("bluefin_gpui.js", "text/javascript")
        val WASM = GpuiRoute("bluefin_gpui_bg.wasm", "application/wasm")
        val WORKER = GpuiRoute("media-worker.js", "text/javascript")
        val NETWORK = GpuiRoute()
        val DENY = GpuiRoute()
        private val snippet = Regex("""snippets/[A-Za-z0-9_-]{1,80}-[0-9a-f]{16}/[A-Za-z0-9_-]{1,96}\.js""")
        fun module(path: String) = when (path) {
            MODULE.file -> MODULE
            WASM.file -> WASM
            WORKER.file -> WORKER
            else -> if (snippet.matches(path)) GpuiRoute(path, "text/javascript") else DENY
        }
    }
}

internal class GpuiWebPolicy(configuredOrigin: String) {
    // The web client uses mode=same-origin, credentials=omit and redirect=error.
    // Only package configuration can enable the anonymous JSON POST. Never
    // derive a document origin from an Intent, an account, or a page request.
    private val service = youtubePublicOrigin(configuredOrigin)?.takeIf {
        it != ASSETS_ORIGIN && catalogPublicHttps("$it/")
    }
    val origin = service ?: ASSETS_ORIGIN
    private val base = "$origin/gpui/"
    val entry = base + GpuiRoute.INDEX.file
    val worker = base + GpuiRoute.WORKER.file

    fun acceptsConnect(page: String?, data: String?, hasPorts: Boolean) =
        page == entry && data == "" && !hasPorts

    // The process-wide service worker client must leave unrelated WebViews alone.
    fun workerRoute(url: String, method: String): GpuiRoute? = when {
        url == worker && method == "GET" -> GpuiRoute.WORKER
        url.startsWith("$origin/") -> GpuiRoute.DENY
        else -> null
    }

    fun route(url: String, method: String, mainFrame: Boolean, headers: Set<String> = emptySet()): GpuiRoute {
        if (mainFrame) return if (method == "GET" && url == entry) GpuiRoute.INDEX else GpuiRoute.DENY
        if (method == "GET" && url.startsWith(base)) return GpuiRoute.module(url.removePrefix(base))
        if (headers.any { it.lowercase() in privateHeaders }) return GpuiRoute.DENY
        if (method == "POST" && service != null && url == "$service/Bluefin/Public/v1/read") return GpuiRoute.NETWORK
        if (method != "GET") return GpuiRoute.DENY
        if (url.startsWith("$origin/") || !catalogPublicHttps(url)) return GpuiRoute.DENY
        val uri = URI(url)
        return if (uri.host in mediaHosts && uri.rawQuery == null) GpuiRoute.NETWORK else GpuiRoute.DENY
    }

    fun publisher(url: String, mainFrame: Boolean, gesture: Boolean): Boolean {
        if (!mainFrame || !gesture || !catalogPublicHttps(url)) return false
        val uri = URI(url)
        return uri.host in publisherHosts && (uri.rawQuery == null ||
            uri.host == "incompetech.com" && uri.rawPath == "/music/royalty-free/index.html" &&
                uri.rawQuery.matches(Regex("isrc=[A-Z0-9]{12}")))
    }

    fun contentPolicy(module: String): String {
        val media = mediaHosts.joinToString(" ") { "https://$it" }
        return "default-src 'none'; base-uri 'none'; frame-src 'none'; frame-ancestors 'none'; form-action 'none'; " +
            "script-src 'self' 'wasm-unsafe-eval' 'sha256-${digest(module)}'; style-src 'unsafe-inline'; " +
            "worker-src $worker; connect-src 'self' https://video.blender.org/lazy-static/thumbnails/; media-src ${base}bluefin-media/ $media https://*.archive.org"
    }

    private val privateHeaders = setOf("authorization", "proxy-authorization", "cookie", "x-emby-token",
        "x-emby-authorization", "x-mediabrowser-token", "x-api-key")
}

private fun digest(value: String): String =
    Base64.getEncoder().encodeToString(MessageDigest.getInstance("SHA-256").digest(value.toByteArray()))

// Import only reviewed public switches and removals, never custom source URLs,
// account data or credentials. GPUI keeps its choices until native settings
// change. No JavaScript interface can write to the native stores.
internal fun gpuiSourceSeed(access: FreeLibraryAccess, live: Boolean): String {
    val removed = access.removedItems.filter { it.substringBefore('/') in freeLibrarySourceIds }
        .sorted().map { it.replaceFirst('/', '|') }
    val prefs = JSONObject()
        .put("country", access.country)
        .put("enabled", access.masterEnabled)
        .put("sourceOverrides", JSONObject(freeLibrarySourceIds.associateWith(access::enabled)))
        .put("removedItemIds", JSONArray(removed)).toString()
    // Keep the web client's own bounds. Never truncate a hidden-item list.
    require(removed.size <= 2000 && prefs.toByteArray().size <= 65536)
    val stamp = digest("$live:$prefs")
    return """
        if (localStorage.getItem('bluefin.android.publicSeed') !== '$stamp') {
          localStorage.setItem('bluefin.freeLibraries.v1', ${JSONObject.quote(prefs).replace("<", "\\u003c")})
          localStorage.setItem('bluefin.freeTV.enabled', '$live')
          localStorage.setItem('bluefin.android.publicSeed', '$stamp')
        }
    """.trimIndent()
}

// Only the main document receives the port from WebView.postWebMessage. Keep
// it in the module closure and send a fixed empty signal, never event data.
private fun connectHandler(policy: GpuiWebPolicy) = """
    if (window === window.top && location.href === '${policy.entry}') {
      document.documentElement.dataset.bluefinAndroid = 'true'
      window.addEventListener('message', function bindConnect(message) {
        if (!message.isTrusted || message.source !== null || message.data !== '' || message.ports.length !== 1) return
        window.removeEventListener('message', bindConnect)
        const port = message.ports[0]
        window.addEventListener('bluefin-connect', event => {
          if (event.target !== window || event.constructor !== Event || 'detail' in event ||
              location.href !== '${policy.entry}' || !navigator.userActivation?.isActive) return
          port.postMessage('')
        })
      })
    }
""".trimIndent()

// Prepend the seed and handler before Rust reads localStorage and host flags.
// Bind the CSP hash to the exact script the WebView will receive.
internal class GpuiDocument(index: String, seed: String, policy: GpuiWebPolicy, television: Boolean = false) {
    private val tag = "<script type=\"module\">"
    private val normalized = index.replace("\r\n", "\n").replace('\r', '\n')
    private val script = normalized.substringAfter(tag, "").substringBefore("</script>", "")
    init { require("bluefin_gpui.js" in script) }
    private val layout = if (television) "document.documentElement.dataset.bluefinTv = 'true';\n" else ""
    private val prefix = layout + seed + "\n" + connectHandler(policy) + "\n"
    val html = normalized.replaceFirst(tag, tag + prefix)
    val csp = policy.contentPolicy(prefix + script)
}
