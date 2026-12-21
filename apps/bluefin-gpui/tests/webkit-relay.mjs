// Opt-in network regression. Two disposable WebKit profiles, the deployed
// module and the public iroh relays. Never print credentials or fragments.
// Run with node tests/webkit-relay.mjs --live on a WebKit-capable test host.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
const { webkit } = createRequire(import.meta.url)('playwright')
assert(process.argv.includes('--live'), 'Use --live to test the public release')
const browser = await webkit.launch()
const origin = 'https://bluefin.mov'
let stage = 'load'
async function peer() {
  const context = await browser.newContext({serviceWorkers:'block',isMobile:true,hasTouch:true})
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
  const [a,b] = await Promise.all([peer(),peer()])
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
  console.log('Independent WebKit profiles confirmed both device records through the public relays.')
} catch {
  console.error('WebKit pairing failed during '+stage)
  process.exitCode = 1
} finally {
  await browser.close()
}
