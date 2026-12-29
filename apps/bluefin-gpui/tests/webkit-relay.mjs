// Opt-in network regression with two disposable profiles and the public
// iroh relays. Never print credentials or fragments.
// Run with node tests/webkit-relay.mjs --live on a WebKit-capable test host.
// Pass a static build directory instead to pair WebKit with Chromium.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const { webkit, chromium } = createRequire(import.meta.url)('playwright')
assert(process.argv[2], 'Supply a static build directory or --live')
const site = process.argv[2] === '--live' ? undefined : resolve(process.argv[2])
if (site) assert(existsSync(join(site,'index.html')))
const sender = await webkit.launch()
let recipient
const origin = 'https://bluefin.mov'
let stage = 'load'
async function peer(browser) {
  const context = await browser.newContext({serviceWorkers:'block',isMobile:true,hasTouch:true})
  if (site) await context.route('**/*', route => {
    const request = route.request(), url = new URL(request.url())
    if (request.method() !== 'GET' || request.postData() || request.headers().authorization ||
        request.headers().cookie || url.search) return route.abort()
    if (url.pathname === '/ping' && /^https:\/\/(use1-1|usw1-1)\.relay\.n0\.iroh\.link$/.test(url.origin))
      return route.continue()
    if (url.origin !== origin) return route.abort()
    const path = join(site,url.pathname === '/' ? 'index.html' : url.pathname.slice(1))
    if (!existsSync(path)) return route.abort()
    return route.fulfill({path,contentType:extname(path) === '.js' ? 'text/javascript' : undefined})
  })
  const page = await context.newPage()
  await page.goto(origin)
  await page.evaluate(async () => {
    const boot = [...document.scripts].find(s => s.src.endsWith('/boot.js')).src
    const mod = await import(new URL('bluefin_gpui.js',boot).href)
    const wasm = await fetch(new URL('bluefin.wasm.bin',boot))
    const bytes = await new Response(wasm.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer()
    await mod.default({module_or_path:bytes})
    window.link = async op => JSON.parse(await mod.webDeviceLinks(JSON.stringify(op),true))
  })
  assert(await page.evaluate(async () => (await link({operation:'status'})).peers.length === 0))
  return page
}
try {
  recipient = site ? await chromium.launch() : sender
  const [a,b] = await Promise.all([peer(sender),peer(recipient)])
  stage = 'issue'
  const code = await a.evaluate(async () =>
    (await link({operation:'issue',lifetimeSeconds:120,deviceOnly:true})).invitation.code)
  stage = 'claim'
  const saved = await b.evaluate(async code => !!(await link({
    operation:'claim',code:location.origin+'/#bluefin-connect='+code,deviceOnly:true
  })).pending,code)
  assert(saved)
  stage = 'reciprocal receipt'
  await Promise.all([a,b].map(page => page.waitForFunction(async () => {
    try {
      const state = await link({operation:'status'})
      return state.peers.length === 1 && !state.pending && !state.issuing
    } catch { return false }
  },null,{timeout:60000,polling:300})))
  console.log((site ? 'WebKit and Chromium' : 'Independent WebKit profiles') +
    ' confirmed both device records through the public relays.')
} catch {
  console.error('WebKit pairing failed during '+stage)
  process.exitCode = 1
} finally {
  if (recipient && recipient !== sender) await recipient.close()
  await sender.close()
}
