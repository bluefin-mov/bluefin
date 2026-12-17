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
export async function lookup(request, read = fetch) {
  const url = new URL(request.url)
  if (request.method !== 'GET' || url.search || url.hash || url.username || url.password) return failure(404)
  if (request.headers.get('Sec-Fetch-Site') === 'cross-site') return failure(403)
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
