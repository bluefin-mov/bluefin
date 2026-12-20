// A fixed-origin transport for the Rust watch-page parser. Never forward
// viewer headers, library URLs, search terms, account identifiers or cookies.
const limit = 2500000
const origin = 'https://www.themoviedb.org'
const headers = {
  'Cache-Control': 'no-store', 'Cross-Origin-Resource-Policy': 'same-origin',
  'Content-Security-Policy': "default-src 'none'; frame-ancestors 'none'; sandbox",
  'X-Content-Type-Options': 'nosniff', 'Referrer-Policy': 'no-referrer',
  'Content-Type': 'application/octet-stream'
}
const failure = status => new Response(null, { status, headers })
// Only the catalog's readable US editions. These mirror files do not grant
// browser CORS. The client checks the selected book, grant and full text again.
const editions = new Set([
  11, 43, 84, 98, 145, 174, 345, 394, 1184, 1232, 1259, 1260, 1342, 1513, 1661,
  1727, 1952, 2160, 2554, 2600, 2641, 2680, 2701, 37106, 37683, 49297, 64317,
  65238, 67979, 78027
])
const textLimit = 4 * 1024 * 1024
async function book(id, read, portable, art) {
  if (!editions.has(Number(id)) && !(art && (id === '100' || id === '62383'))) return failure(404)
  const max = !art ? textLimit : art === 'cover' ? 1024 * 1024 : 256 * 1024
  const mime = art ? 'image/jpeg' : 'text/plain'
  const parent = id.slice(0, -1).split('').join('/')
  const file = art === 'cover'
    ? 'https://www.gutenberg.org/files/' + id + '/' + id + '-h/images/cover.jpg'
    : art === 'thumbnail'
    ? 'https://www.gutenberg.org/cache/epub/' + id + '/pg' + id + '.cover.medium.jpg'
    : 'https://mirrors.xmission.com/gutenberg/' + parent + '/' + id + '/' + id + '-0.txt'
  try {
    const source = await read(file, {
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
      headers: { ...headers, 'Content-Type': art ? mime : 'text/plain; charset=utf-8', ...(portable ? {
        'Access-Control-Allow-Origin': 'http://127.0.0.1:48327', 'Cross-Origin-Resource-Policy': 'cross-origin'
      } : {}) }
    })
  } catch { return failure(502) }
}
export async function lookup(request, read = fetch) {
  const url = new URL(request.url)
  if (request.method !== 'GET' || url.search || url.hash || url.username || url.password) return failure(404)
  const edition = /^\/catalog\/books\/([1-9][0-9]{0,4})(?:\/(cover|thumbnail))?$/.exec(url.pathname)
  const portable = edition && request.headers.get('Origin') === 'http://127.0.0.1:48327'
  if (!portable && request.headers.get('Sec-Fetch-Site') === 'cross-site') return failure(403)
  if (edition) return book(edition[1], read, portable, edition[2])
  if (url.pathname === '/catalog/country') {
    const code = request.cf?.country
    return /^[A-Z]{2}$/.test(code) && code !== 'XX' ? new Response(code, { headers }) : failure(404)
  }
  const artwork = /^\/catalog\/art\/(movie|tv)\/([1-9][0-9]{0,9})$/.exec(url.pathname)
  const match = artwork || /^\/catalog\/watch\/(movie|tv)\/([1-9][0-9]{0,9})\/([A-Z]{2})$/.exec(url.pathname)
  if (!match) return failure(404)
  const [, kind, id, country] = match
  const target = new URL('/' + kind + '/' + id + (artwork ? '/images/logos' : '/watch?locale=' + country), origin)
  const signal = AbortSignal.timeout(9000)
  try {
    let response
    for (let i = 0; i < 2; i++) {
      response = await read(target.href, {
        redirect: 'manual', signal,
        headers: { 'User-Agent': 'Bluefin/1.0 (https://bluefin.mov)', Accept: 'text/html' },
        cf: { cacheEverything: true, cacheTtlByStatus: { '200': 900, '400-599': 0 } }
      })
      if (response.status === 200) break
      await response.body?.cancel()
      if (![301, 302, 307, 308].includes(response.status)) return failure(502)
      const next = new URL(response.headers.get('location') || '', origin)
      const path = /^\/(movie|tv)\/([1-9][0-9]*)(?:-[^/]+)?\/(watch|images\/logos)\/?$/.exec(next.pathname)
      if (next.origin !== origin || next.username || next.password || next.hash ||
          path?.[1] !== kind || path[2] !== id || path[3] !== (artwork ? 'images/logos' : 'watch') || next.search !== target.search) return failure(502)
      target.pathname = next.pathname
    }
    if (response.status !== 200 || !response.body || !/^text\/html\b/i.test(response.headers.get('content-type')) ||
        Number(response.headers.get('content-length')) > limit) {
      await response.body?.cancel()
      return failure(502)
    }
    let size = 0
    const bounded = new TransformStream({ transform(chunk, controller) {
      size += chunk.byteLength
      if (size > limit) throw Error('Watch page too large')
      controller.enqueue(chunk)
    } })
    return new Response(response.body.pipeThrough(bounded), {
      headers: { ...headers, 'X-Bluefin-Page': target.href }
    })
  } catch { return failure(502) }
}
export default { fetch(request) { return lookup(request) } }
