// Fixed public resources only. Never forward browser credentials or profile data.
const headers = {
  'Cache-Control': 'no-store', 'Cross-Origin-Resource-Policy': 'same-origin',
  'Content-Security-Policy': "default-src 'none'; frame-ancestors 'none'; sandbox",
  'X-Content-Type-Options': 'nosniff', 'Referrer-Policy': 'no-referrer',
  'Content-Type': 'application/octet-stream'
}
const failure = status => new Response(null, { status, headers })
const desktop = 'http://localhost:48327'
// Cache only a neutral matchday. Add CORS after the cache read so desktop
// and website requests can safely use the same key in either order.
function scoreResponse(response, origin) {
  const result = new Response(response.body, response)
  result.headers.set('Vary', 'Origin')
  if (origin === desktop) {
    result.headers.set('Access-Control-Allow-Origin', desktop)
    result.headers.set('Cross-Origin-Resource-Policy', 'cross-origin')
    result.headers.set('Access-Control-Expose-Headers', 'Age, Date')
  }
  return result
}
// Only the catalog's readable US editions. These mirror files do not grant
// browser CORS. The client checks the selected book, grant and full text again.
const editions = new Set([
  11, 43, 84, 98, 145, 174, 345, 394, 1184, 1232, 1259, 1260, 1342, 1513, 1661,
  1727, 1952, 2160, 2554, 2600, 2641, 2680, 2701, 37106, 37683, 49297, 64317,
  65238, 67979, 78027
])
const textLimit = 4 * 1024 * 1024
async function book(id, read, portable, country) {
  if (!editions.has(Number(id))) return failure(404)
  // These editions were cleared for US delivery only. Check every request
  // before touching a cached copy, including requests from the portable app.
  if (country !== 'US') return failure(403)
  const max = textLimit
  const mime = 'text/plain'
  const parent = id.slice(0, -1).split('').join('/')
  const file = 'https://mirrors.xmission.com/gutenberg/' + parent + '/' + id + '/' + id + '-0.txt'
  try {
    const source = await read(file, {
      cf: { cacheEverything: true, cacheTtlByStatus: { '200': 86400, '400-599': 0 } },
      redirect: 'manual', signal: AbortSignal.timeout(20000),
      headers: { 'Accept': mime, 'User-Agent': 'Bluefin/1.0 (https://bluefin.mov)' }
    })
    const type = source.headers.get('content-type')?.split(';')[0].trim().toLowerCase()
    if (source.status !== 200 || !source.body || type !== mime ||
        source.headers.has('content-range') || Number(source.headers.get('content-length')) > max) {
      await source.body?.cancel()
      return failure(502)
    }
    let size = 0
    const bounded = new TransformStream({ transform(chunk, controller) {
      size += chunk.byteLength
      if (size > max) throw Error('Edition exceeds the reader limit')
      controller.enqueue(chunk)
    } })
    return new Response(source.body.pipeThrough(bounded), {
      headers: { ...headers, 'Vary': 'Origin', 'Content-Type': 'text/plain; charset=utf-8', ...(portable ? {
        'Access-Control-Allow-Origin': 'http://127.0.0.1:48327', 'Cross-Origin-Resource-Policy': 'cross-origin'
      } : {}) }
    })
  } catch { return failure(502) }
}
export async function lookup(request, read = fetch, env, ctx) {
  const url = new URL(request.url)
  if (request.method !== 'GET' || url.search || url.hash || url.username || url.password) return failure(404)
  const edition = /^\/catalog\/books\/([1-9][0-9]{0,4})$/.exec(url.pathname)
  const league = /^\/catalog\/scores\/(pl|bl1|bl2|ffb1|del|nfl)$/.exec(url.pathname)?.[1]
  const origin = request.headers.get('Origin')
  const portable = (league && origin === desktop) || (edition && origin === 'http://127.0.0.1:48327')
  if (!portable && request.headers.get('Sec-Fetch-Site') === 'cross-site') return failure(403)
  if (edition) return book(edition[1], read, portable, request.cf?.country)
  if (url.pathname === '/catalog/country') {
    const code = request.cf?.country
    return /^[A-Z]{2}$/.test(code) && code !== 'XX' ? new Response(code, { headers }) : failure(404)
  }
  if (!league) return failure(404)
  try {
    const key = new Request('https://bluefin.mov/catalog/scores/' + league)
    const cache = globalThis.caches?.default
    const hit = await cache?.match(key).catch(() => null)
    if (hit) return scoreResponse(hit, origin)
    const scores = await env.SCORES.getByName(league).read(league)
    if (!scores) return failure(503)
    const ttl = Math.max(0, Math.min(21600, Math.floor((scores.until - Date.now()) / 1000)))
    const response = Response.json(scores, {headers: {...headers,
      'Content-Type':'application/json', 'Cache-Control':'public, max-age=' + ttl}})
    if (ttl && cache && ctx) ctx.waitUntil(cache.put(key, response.clone()).catch(() => {}))
    return scoreResponse(response, origin)
  } catch { return failure(503) }
}
export default { fetch(request, env, ctx) { return lookup(request, fetch, env, ctx) } }
