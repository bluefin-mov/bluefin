package org.bluefin.android

import java.net.URI
import java.security.MessageDigest
import java.util.Base64
import org.json.JSONArray
import org.json.JSONObject

private const val ASSETS_ORIGIN = "https://appassets.androidplatform.net"

// Media elements use these hosts. Artwork is admitted separately below.
// The Rust catalog owns the item, country, source and exact stream selection.
private val mediaHosts = setOf(
    "video.blender.org", "test-streams.mux.dev", "www.peach.themazzone.com",
    "incompetech.com", "ccmixter.org", "archive.org", "www.archive.org", "tile.loc.gov",
    "d34w7g4gy10iej.cloudfront.net", "streams.prd.commavservices.eu", "stream.radioparadise.com"
)
private val publisherHosts = freeLibrarySourceIds.flatMap(::sourceHosts).toSet() +
    setOf("audiovisual.ec.europa.eu", "radioparadise.com")

private val wikiFields = setOf("action", "format", "formatversion", "origin", "prop", "ppprop",
    "pithumbsize", "pilimit", "pilicense", "generator", "gsrsearch", "gsrlimit", "gsroffset",
    "pageids", "exintro", "explaintext", "exchars", "titles")
private val podcastPage = Regex("""https://podcasts\.apple\.com/us/podcast/[A-Za-z0-9%_-]+/id[0-9]{1,12}(\?i=[0-9]{1,16})?""")
private val storeLink = Regex("""https://(?:books\.apple\.com/[a-z]{2}/(?:audio)?book|podcasts\.apple\.com/[a-z]{2}/podcast)/id[1-9][0-9]{0,15}""")
// These are explicit handoffs from the trusted page, never fetch targets.
// A provider search accepts one encoded title and no arbitrary parameters.
private val gameDestinations = setOf(
    "https://moonlight-stream.org/",
    "https://store.steampowered.com/remoteplay/",
    "https://docs.lizardbyte.dev/projects/sunshine/latest/"
)

private val sportsDestinations = setOf(
    "https://www.nfl.com/ways-to-watch",
    "https://www.nfl.com/network/watch/how-to-watch",
    "https://www.foxsports.com/live",
    "https://www.paramountplus.com/shows/nfl-on-cbs/",
    "https://www.nbcsports.com/watch",
    "https://www.espn.com/watch/",
    "https://www.netflix.com/",
    "https://www.primevideo.com/",
    "https://www.amazon.com/salp/tnf",
    PRIME_FOOTBALL_TWITCH,
    "https://www.peacocktv.com/sports",
    "https://www.paramountplus.com/live-tv/",
    "https://tv.apple.com/",
)
private val availabilityLinks = listOf(
    Regex("""https://www\.espn\.com/[A-Za-z0-9._/-]+/(?:gameId|eventId|id)/[0-9]{1,20}(?:/[A-Za-z0-9._/-]*)?"""),
    Regex("""https://www\.espn\.com/golf/leaderboard\?tournamentId=[0-9]{1,20}"""),
    Regex("""https://www\.themoviedb\.org/(?:movie|tv)/[1-9][0-9]{0,11}/watch(?:\?locale=[A-Z]{2})?"""),
    Regex("""https://tv\.apple\.com/(?:[a-z]{2}/)?(?:movie|show)/umc\.cmc\.[a-z0-9]{22,25}"""),
    Regex("""https://itunes\.apple\.com/[a-z]{2}/movie/id[1-9][0-9]{0,15}"""),
    Regex("""https://(?:music|itunes)\.apple\.com/(?:[a-z]{2}/)?(?:song|artist)/(?:id)?[1-9][0-9]{0,15}"""),
    Regex("""https://(?:music|itunes)\.apple\.com/(?:[a-z]{2}/)?album/(?:id)?[1-9][0-9]{0,15}(?:\?i=[1-9][0-9]{0,15})?"""),
    Regex("""https://open\.spotify\.com/(?:track|artist|album)/[A-Za-z0-9]{22}"""),
    Regex("""https://(?:listen\.)?tidal\.com/(?:browse/)?(?:track|artist|album)/[1-9][0-9]{0,15}"""),
    Regex("""https://musicbrainz\.org/(?:artist|release|release-group|recording|work)/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}"""),
    Regex("""https://(?:tv|music)\.apple\.com/(?:[a-z]{2}/)?search\?term=[A-Za-z0-9._*%+-]+"""),
    Regex("""https://(?:www\.justwatch\.com/[a-z]{2}|bandcamp\.com|search\.worldcat\.org)/search\?q=[A-Za-z0-9._*%+-]+"""),
    Regex("""https://play\.google\.com/store/search\?c=books&q=[A-Za-z0-9._*%+-]+"""),
    Regex("""https://www\.youtube\.com/results\?search_query=[A-Za-z0-9._*%+-]+"""),
    Regex("""https://open\.spotify\.com/search/[A-Za-z0-9._*%-]+""")
)
private val podcastReads = listOf(
    Regex("""https://itunes\.apple\.com/lookup\?id=[1-9][0-9]{0,15}&country=[A-Z]{2}"""),
    Regex("""https://itunes\.apple\.com/search\?term=(?:[A-Za-z0-9.*_+-]|%[0-9A-F]{2}){1,120}&country=[A-Z]{2}&media=(ebook|audiobook|podcast)&entity=\1&limit=(30|60|120|200)"""),
    Regex("""https://is[1-5]-ssl\.mzstatic\.com/image/thumb/[A-Za-z0-9._/-]+/(100x100bb|600x600bb)\.jpg"""),
    Regex("""https://image\.tmdb\.org/t/p/(w185|w342|w500|w780|w1280)/[A-Za-z0-9_-]{1,92}\.jpg"""),
    Regex("""https://itunes\.apple\.com/lookup\?id=[0-9]{1,12}&entity=podcastEpisode&limit=30"""),
    Regex("""https://is1-ssl\.mzstatic\.com/image/thumb/Podcasts[0-9]{0,3}/v4/[A-Za-z0-9._%/-]+/(100x100bb|160x160bb|600x600bb)\.jpg"""),
    Regex("""https://www3\.nhk\.or\.jp/nhkworld/(upld/medias/en/radio/news|lesson/en/mp3)/[A-Za-z0-9_-]+\.mp3"""),
    Regex("""https://voa-audio\.voanews\.eu/vle/[0-9]{4}/[0-9]{2}/[0-9]{2}/[A-Za-z0-9_-]+\.mp3"""),
    Regex("""https://cdn\.eso\.org/videos/hd_and_apple/[A-Za-z0-9_-]+\.m4v"""),
    Regex("""https://media\.podcasts\.ox\.ac\.uk/[A-Za-z0-9_-]+/[A-Za-z0-9_-]+/[A-Za-z0-9_-]+\.(mp4|mp3)""")
)

internal class GpuiRoute private constructor(val file: String = "", val mime: String = "") {
    companion object {
        val INDEX = GpuiRoute("index.html", "text/html")
        val MODULE = GpuiRoute("bluefin_gpui.js", "text/javascript")
        val WASM = GpuiRoute("bluefin_gpui_bg.wasm", "application/wasm")
        val MESH_POLICY = GpuiRoute("mesh-policy.json", "application/json")
        val WORKER = GpuiRoute("media-worker.js", "text/javascript")
        val NETWORK = GpuiRoute()
        val DENY = GpuiRoute()
        // Match the build's import allowlist without opening arbitrary nested paths.
        private val snippet = Regex("""snippets/[A-Za-z0-9_-]{1,80}-[0-9a-f]{16}/[A-Za-z0-9_-]{1,96}\.js""")
        private val sportsPlayer = Regex("""snippets/bluefin-gpui-[0-9a-f]{16}/site/sports-player\.js""")
        private val roomImages = (listOf(
            "walnut", "amplifier", "heritage", "den-360", "parlor-360", "loft-360", "cinema-360",
            "auditorium-360", "oled-360", "waterfront", "still-life", "den", "parlor", "loft",
            "cinema", "nocturne", "textiles", "coast", "moon-print"
        ) + (0..5).map { "radiance-$it" } + (0..10).flatMap { listOf("seat-$it", "upright-$it") }).map { "$it.webp" }.toSet()
        fun module(path: String) = when (path) {
            MODULE.file -> MODULE
            WASM.file -> WASM
            WORKER.file -> WORKER
            MESH_POLICY.file -> MESH_POLICY
            "room-mic.js" -> GpuiRoute(path, "text/javascript")
            "heritage.bin", "furnishings.bin", "fixtures.bin", "lunar.bin" -> GpuiRoute(path, "application/octet-stream")
            in roomImages -> GpuiRoute(path, "image/webp")
            else -> if (snippet.matches(path) || sportsPlayer.matches(path)) {
                GpuiRoute(path, "text/javascript")
            } else DENY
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
    val hasPublicService get() = service != null
    val origin = service ?: ASSETS_ORIGIN
    private val base = "$origin/gpui/"
    val entry = base + GpuiRoute.INDEX.file
    val worker = base + GpuiRoute.WORKER.file

    // WebView.url can already report the destination while evaluateJavascript
    // still runs in its initial blank document. Only the packaged page can
    // report success or failure. The Activity still bounds the total wait.
    val startupProbe = """(() => {
      if (window !== window.top || location.href !== '$entry' || document.readyState === 'loading') return 0
      if (!window.isSecureContext || !window.WebAssembly) return -1
      if (document.querySelector('#status')?.textContent.includes('could not start')) return -2
      if (document.querySelector('body > p')?.textContent.includes('Failed to initialize browser graphics')) return -3
      return document.querySelector('body > canvas') && document.querySelector('body > textarea') ? 1 : 0
    })()"""

    fun acceptsConnect(page: String?, data: String?, hasPorts: Boolean) =
        page == entry && data == "" && !hasPorts

    // The process-wide service worker client must leave unrelated WebViews alone.
    fun workerRoute(url: String, method: String): GpuiRoute? = when {
        url == worker && method == "GET" -> GpuiRoute.WORKER
        url.startsWith("$origin/") -> GpuiRoute.DENY
        else -> null
    }

    fun route(url: String, method: String, mainFrame: Boolean, headers: Set<String> = emptySet(),
              destination: String? = null): GpuiRoute {
        if (mainFrame) return if (method == "GET" && url == entry) GpuiRoute.INDEX else GpuiRoute.DENY
        if (method == "GET" && url.startsWith(base)) return GpuiRoute.module(url.removePrefix(base))
        if (headers.any(::isCredentialHeader)) return GpuiRoute.DENY
        if (method == "POST" && service != null && url == "$service/Bluefin/Public/v1/read") return GpuiRoute.NETWORK
        if (method != "GET") return GpuiRoute.DENY
        if (service != null && (url == "$service/Bluefin/Public/YouTube/Highlights" ||
            gpuiYouTubeCatalog(url, service))) return GpuiRoute.NETWORK
        if (url.startsWith("$origin/") || !catalogPublicHttps(url)) return GpuiRoute.DENY
        // Only the Connect latency probes need an HTTP route. WebSockets
        // are restricted by the document's connect-src policy below.
        if (url == "https://use1-1.relay.n0.iroh.link/ping" ||
            url == "https://usw1-1.relay.n0.iroh.link/ping") return GpuiRoute.NETWORK
        // Media-only requests from the native decoder. Fetch, script and
        // navigation requests never inherit the station media permission.
        if (destination == "audio" || destination == "video") return GpuiRoute.NETWORK
        if (url.matches(Regex("""https://i\.ytimg\.com/vi/[A-Za-z0-9_-]{11}/mqdefault\.jpg"""))) return GpuiRoute.NETWORK
        if (url.length <= 256 && url.matches(Regex("""https://a\.espncdn\.com/i/teamlogos/[A-Za-z0-9_./-]+\.png""")) &&
            ".." !in url && "//" !in url.removePrefix("https://")) return GpuiRoute.NETWORK
        val uri = URI(url)
        if (url.length <= 8192 && uri.fragment == null && uri.port == -1 && uri.rawUserInfo == null) {
            val query = uri.rawQuery.orEmpty()
            if (uri.host == "all.api.radio-browser.info" && uri.rawPath == "/json/stations/search" &&
                query.matches(Regex("""hidebroken=true&limit=100&offset=[0-9]{1,10}&order=votes&reverse=true(&(name|tag|countrycode)=[^&]{1,1024})?""")))
                return GpuiRoute.NETWORK
            if (uri.host == "en.wikipedia.org" && uri.rawPath == "/w/api.php" &&
                query.startsWith("action=query&format=json&formatversion=2&origin=*&") &&
                query.split('&').all { it.substringBefore('=') in wikiFields }) return GpuiRoute.NETWORK
            if (uri.host == "query.wikidata.org" && uri.rawPath == "/sparql" &&
                query.startsWith("format=json&query=SELECT+DISTINCT+") &&
                '&' !in query.substringAfter('&')) return GpuiRoute.NETWORK
            if (uri.host in setOf("upload.wikimedia.org", "thumb.wikimedia.org") &&
                uri.rawQuery == null && ".." !in uri.path && "//" !in uri.path &&
                uri.path.matches(Regex("""/wikipedia/(commons|en)/.+\.(?i:png|jpe?g)"""))) return GpuiRoute.NETWORK
        }
        if (url.length <= 1024 && ".." !in uri.path && "//" !in uri.path &&
            podcastReads.any { it.matches(url) }) return GpuiRoute.NETWORK
        if (uri.host?.matches(Regex("""[a-z0-9-]+(?:\.[a-z0-9-]+)*\.archive\.org""")) == true &&
            uri.rawQuery == null && uri.fragment == null && ".." !in uri.path && "//" !in uri.path &&
            uri.path.endsWith(".mp3", ignoreCase = true)) return GpuiRoute.NETWORK
        return if (uri.host in mediaHosts && uri.rawQuery == null) GpuiRoute.NETWORK else GpuiRoute.DENY
    }

    fun publisher(url: String, mainFrame: Boolean, gesture: Boolean): Boolean {
        if (!mainFrame || !gesture) return false
        // The party host is a single approved fragment. Other publisher links reject fragments.
        if (url == "https://bluefin.mov/#games") return true
        if (!catalogPublicHttps(url)) return false
        if (url in gameDestinations) return true
        val uri = URI(url)
        if (url.matches(Regex("""https://en\.wikipedia\.org/\?curid=[1-9][0-9]{0,11}"""))) return true
        if (podcastPage.matches(url) || storeLink.matches(url)) return true
        if (url in sportsDestinations || isPrimeGamePage(url)) return true
        if (url.length <= 2048 && ".." !in uri.path && availabilityLinks.any { it.matches(url) }) return true
        if (url.length <= 2048 && uri.rawQuery == null && uri.fragment == null &&
            !uri.path.contains("..") && !uri.path.contains('\\') && url.matches(Regex(
                """https://(tv\.apple\.com/[a-z]{2}/(movie|show)|www\.netflix\.com/(title|watch)|www\.disneyplus\.com/(browse|movies|series)|www\.hulu\.com/(movie|series|watch)|play\.max\.com/(movie|show)|www\.paramountplus\.com/(movies|shows)|www\.peacocktv\.com/watch|tv\.youtube\.com/(browse|watch))/[A-Za-z0-9._~%/-]+"""
            ))) return true
        return uri.host in publisherHosts && (uri.rawQuery == null ||
            uri.host == "incompetech.com" && uri.rawPath == "/music/royalty-free/index.html" &&
                uri.rawQuery.matches(Regex("isrc=[A-Z0-9]{12}")))
    }

    fun contentPolicy(module: String): String {
        val media = mediaHosts.joinToString(" ") { "https://$it" }
        return "default-src 'none'; base-uri 'none'; frame-src 'none'; frame-ancestors 'none'; form-action 'none'; " +
            "script-src 'self' 'wasm-unsafe-eval' 'sha256-${digest(module)}'; style-src 'unsafe-inline'; img-src data:; " +
            "worker-src $worker; connect-src 'self' https://use1-1.relay.n0.iroh.link/ping wss://use1-1.relay.n0.iroh.link/relay https://usw1-1.relay.n0.iroh.link/ping wss://usw1-1.relay.n0.iroh.link/relay https://all.api.radio-browser.info/json/stations/search https://en.wikipedia.org/w/api.php https://query.wikidata.org/sparql https://upload.wikimedia.org/wikipedia/ https://thumb.wikimedia.org/wikipedia/ https://video.blender.org/lazy-static/thumbnails/ " +
            "https://i.ytimg.com/vi/ https://a.espncdn.com/i/teamlogos/ https://itunes.apple.com/lookup https://itunes.apple.com/search https://image.tmdb.org/t/p/ https://is1-ssl.mzstatic.com/image/thumb/ https://is2-ssl.mzstatic.com/image/thumb/ https://is3-ssl.mzstatic.com/image/thumb/ https://is4-ssl.mzstatic.com/image/thumb/ https://is5-ssl.mzstatic.com/image/thumb/; media-src https: ${base}bluefin-media/ $media https://*.archive.org " +
            "https://www3.nhk.or.jp/nhkworld/upld/medias/en/radio/news/ https://www3.nhk.or.jp/nhkworld/lesson/en/mp3/ https://voa-audio.voanews.eu/vle/ https://cdn.eso.org/videos/hd_and_apple/ https://media.podcasts.ox.ac.uk"
    }

    // Public WebView requests must also reject provider-prefixed credentials.
    private fun isCredentialHeader(header: String): Boolean {
        val name = header.trim().lowercase()
        return name == "authorization" || name == "cookie" || name == "api-key" || name == "token" ||
            name.endsWith("-authorization") || name.endsWith("-cookie") ||
            name.endsWith("-api-key") || name.endsWith("-token")
    }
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
// it in the module closure. Connect still sends the empty signal. The new
// messages can only read public catalogs or request a checked provider page.
private fun connectHandler(policy: GpuiWebPolicy) = """
    if (window === window.top && location.href === '${policy.entry}') {
      document.documentElement.dataset.bluefinAndroid = 'true'
      let attach
      const ready = new Promise(resolve => { attach = resolve })
      if (!${policy.hasPublicService}) {
        let serial = 0
        window.bluefinPublicRead = async (input, signal) => {
          if (location.href !== '${policy.entry}' || input.length > 16384) throw Error()
          const port = await Promise.race([ready, new Promise((_, reject) => setTimeout(reject, 4000))])
          if (signal.aborted) throw Error()
          const id = ++serial
          const prefix = 'public:' + id + ':'
          return new Promise((resolve, reject) => {
            const done = value => {
              clearTimeout(timer)
              signal.removeEventListener('abort', cancel)
              port.removeEventListener('message', receive)
              if (value) resolve(value)
              else reject(Error('Source unavailable'))
            }
            const cancel = () => { port.postMessage('cancel:' + id); done(null) }
            const receive = event => {
              if (typeof event.data === 'string' && event.data.startsWith(prefix)) done(event.data.slice(prefix.length))
            }
            const timer = setTimeout(cancel, 20000)
            signal.addEventListener('abort', cancel, { once: true })
            port.addEventListener('message', receive)
            port.postMessage(prefix + input)
          })
        }
      }
      let gameSerial=0
      window.bluefinGames={postMessage:async request=>{
        if(location.href!=='${policy.entry}' || !request || !['source','export','cancel'].includes(request.op))throw Error('Game operation unavailable')
        const data=JSON.stringify(request)
        if(data.length>8192)throw Error('Game operation too large')
        const port=await Promise.race([ready,new Promise((_,reject)=>setTimeout(()=>reject(Error('Host unavailable')),4000))])
        if(gameSerial>=2147483646)throw Error('Game session expired. Reopen Bluefin.')
        const id=++gameSerial,prefix='games:'+id+':'
        return new Promise((resolve,reject)=>{
          let parts=[],length=0
          const finish=(value,error)=>{clearTimeout(timer);port.removeEventListener('message',receive);error?reject(Error(error)):resolve(value)}
          const receive=event=>{
            if(typeof event.data!=='string'||!event.data.startsWith(prefix))return
            try{
              let value=JSON.parse(event.data.slice(prefix.length))
              if(typeof value.segment==='string'){
                if(value.sequence!==parts.length||(length+=value.segment.length)>96*1024*1024)throw Error('Invalid game response')
                parts.push(value.segment)
                if(!value.last)return
                value=JSON.parse(parts.join(''));parts=[]
              }
              finish(value,value.error)
            }catch(_){finish(null,'Invalid game response')}
          }
          const timer=setTimeout(()=>{port.postMessage('games:'+(++gameSerial)+':'+JSON.stringify({op:'cancel'}));finish(null,'Game operation timed out')},180000)
          port.addEventListener('message',receive)
          port.postMessage(prefix+data)
        })
      }}
      window.addEventListener('message', function bindConnect(message) {
        if (!message.isTrusted || message.source !== null || message.data !== '' || message.ports.length !== 1) return
        window.removeEventListener('message', bindConnect)
        const port = message.ports[0]
        port.start()
        attach(port)
        window.bluefinOpenYouTube = url => {
          if (location.href !== '${policy.entry}' || !navigator.userActivation?.isActive ||
              typeof url !== 'string' || url.length > 2048) return false
          port.postMessage('youtube:' + url)
          return true
        }
        if (!${policy.hasPublicService}) {
          let loading = null
          window.bluefinYouTubeHighlights = () => {
            if (location.href !== '${policy.entry}') return Promise.reject(Error('Missing page'))
            if (!loading) loading = new Promise((resolve, reject) => {
              const timer = setTimeout(() => reject(Error('Uploads timed out')), 15000)
              port.onmessage = event => {
                if (typeof event.data !== 'string' || (event.data.startsWith('public:')||event.data.startsWith('games:'))) return
                clearTimeout(timer)
                resolve(event.data)
              }
              port.postMessage('highlights')
            }).finally(() => { loading = null; port.onmessage = null })
            return loading
          }
        }
        window.addEventListener('bluefin-music-assistant', event => {
          if (event.target !== window || event.constructor !== Event || 'detail' in event || !event.cancelable ||
              location.href !== '${policy.entry}' || !navigator.userActivation?.isActive) return
          try { port.postMessage('music-assistant'); event.preventDefault() } catch {}
        })
        window.addEventListener('bluefin-remote', event => {
          if (event.target === window && event.constructor === Event && !('detail' in event) &&
              location.href === '${policy.entry}' && navigator.userActivation?.isActive) port.postMessage('remote')
        })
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
