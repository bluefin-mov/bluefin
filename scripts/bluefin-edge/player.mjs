// Deploy as the entry module with the existing availability.mjs module.
// Only the current immutable player's .br.bin URL goes through the Worker
// before static assets. Do not apply the static host's Content-Encoding
// rule to the backing object. Its bytes have already been compressed.
import availability from './availability.mjs'

const compressedPlayer = /^\/assets\/[a-f0-9]{24}\/bluefin\.wasm\.br\.bin$/
export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url)
    if (!compressedPlayer.test(url.pathname)) return availability.fetch(request, env, ctx)
    if (url.search || !['GET', 'HEAD'].includes(request.method)) {
      return new Response(null, { status: 404 })
    }
    // Read the public object by exact path. No cookies, ranges or credentials.
    const asset = await env.ASSETS.fetch(new Request(url, { headers: { 'Accept-Encoding': 'identity' } }))
    if (asset.status !== 200 || !asset.body || asset.headers.has('Content-Encoding')) {
      await asset.body?.cancel()
      return new Response(null, { status: asset.status === 404 ? 404 : 502 })
    }
    const headers = new Headers(asset.headers)
    headers.set('Content-Type', 'application/wasm')
    headers.set('Content-Encoding', 'br')
    headers.set('Cache-Control', 'public, max-age=31536000, immutable, no-transform')
    headers.set('Vary', 'Accept-Encoding')
    if (request.method === 'HEAD') await asset.body.cancel()
    return new Response(request.method === 'HEAD' ? null : asset.body, {
      headers, encodeBody: 'manual'
    })
  }
}
