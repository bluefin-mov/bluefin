// Deploy as the entry module with the existing availability.mjs module.
// Route /remote.html, /catalog/apple-music/token and the current immutable .br.bin through
// the Worker before assets. Do not apply the static host's Content-Encoding
// rule to the backing object. Its bytes have already been compressed.
import availability from './availability.mjs'
import {appleMusicToken} from './apple-music-token.mjs'

// Only a release binding generated from the two signed apps can supply IDs.
// Never infer an app ID from a request, a bundle name or a team ID.
const association = '/.well-known/apple-app-site-association'
function appleAssociation(request, env) {
  const reject = () => new Response(null, {status:404, headers:{'Cache-Control':'no-store'}})
  if (request.url !== 'https://bluefin.mov' + association ||
      !['GET','HEAD'].includes(request.method)) return reject()
  const apps = env?.BLUEFIN_REMOTE_WEB_CREDENTIALS?.webcredentials?.apps
  if (!Array.isArray(apps) || apps.length !== 2 ||
      !apps.every(id => typeof id === 'string' && /^[A-Z0-9]{10}\.mov\.bluefin\.app(?:\.mac)?$/.test(id)) ||
      apps.filter(id => id.endsWith('.mac')).length !== 1) return reject()
  const body = JSON.stringify({webcredentials:{apps}})
  return new Response(request.method === 'HEAD' ? null : body, {headers:{
    'Cache-Control':'public, max-age=300, no-transform',
    'Content-Type':'application/json', 'Content-Length':String(body.length),
    'X-Content-Type-Options':'nosniff', 'Referrer-Policy':'no-referrer'
  }})
}

const compressedPlayer = /^\/assets\/[a-f0-9]{24}\/bluefin\.wasm\.br\.bin$/
export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url)
    if (url.pathname === association) return appleAssociation(request, env)
    if (url.pathname === '/catalog/apple-music/token') {
      // Workers may represent an empty POST as a stream. Verify EOF before
      // passing the same empty request shape as a native browser fetch.
      if (request.method === 'POST' && request.body &&
          (request.headers.get('Content-Length') ?? '0') === '0' &&
          !request.headers.has('Transfer-Encoding')) {
        const reader = request.body.getReader()
        try {
          const {done} = await reader.read()
          if (done) return appleMusicToken(new Request(request.url, {
            method:'POST',headers:request.headers
          }), env)
        } catch {
          // Interrupted requests are not eligible for a token.
        } finally {
          reader.releaseLock()
        }
      }
      return appleMusicToken(request, env)
    }
    // The native viewer approves one exact URL. Resolve the host's clean
    // HTML path internally, never redirect the approved top-level page.
    if (url.pathname === '/remote.html') {
      if (url.search || !['GET', 'HEAD'].includes(request.method)) return new Response(null, {status: 404})
      const page = await env.ASSETS.fetch(new Request(new URL('/remote', url), {redirect: 'manual'}))
      const type = page.headers.get('Content-Type')?.split(';')[0].trim().toLowerCase()
      if (page.status !== 200 || !page.body || type !== 'text/html') {
        await page.body?.cancel()
        return new Response(null, {status: page.status === 404 ? 404 : 502})
      }
      const headers = new Headers(page.headers)
      headers.set('Cache-Control', 'public, no-cache')
      if (request.method === 'HEAD') await page.body.cancel()
      return new Response(request.method === 'HEAD' ? null : page.body, {headers})
    }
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
