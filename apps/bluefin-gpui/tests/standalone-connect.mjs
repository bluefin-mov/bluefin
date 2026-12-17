// Opt-in end-to-end test with two disposable authenticators. Pass --live for
// the public origin, otherwise supply a built static directory. Never print
// the invitation, manual secret, device identifiers, passkeys or screenshots.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
const require = createRequire(import.meta.url)
const { chromium } = require('playwright')
const reader = require('zxing-wasm/reader')
reader.prepareZXingModule({overrides:{wasmBinary:readFileSync(require.resolve('zxing-wasm/reader/zxing_reader.wasm'))}})
const origin = 'https://bluefin.mov'
const live = process.argv[2] === '--live'
const site = live ? null : resolve(process.argv[2])
const manual = process.argv.includes('--manual')
// A manual code first has to resolve the invitation at the issuer. The
// full QR can be saved even if the issuing page has already gone away.
const resume = process.argv.includes('--resume')
assert(!(resume && manual), 'Run --resume with the self-contained QR')
const headers = {}
if (site) for (const rule of readFileSync(join(site,'_headers'),'utf8').split('\n').slice(1)) {
  if (!rule.startsWith('  ')) break
  const i = rule.indexOf(':')
  headers[rule.slice(2,i)] = rule.slice(i+1).trim()
}
const mime = {'.woff2':'font/woff2','.svg':'image/svg+xml','.js':'text/javascript','.html':'text/html','.css':'text/css','.png':'image/png','.json':'application/json'}
const browser = await chromium.launch({args:[
  '--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader','--enable-webgl',
  '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface',
  '--disable-background-timer-throttling','--disable-renderer-backgrounding','--disable-backgrounding-occluded-windows',
  ...(live && process.env.BLUEFIN_EDGE_IP ? ['--host-resolver-rules=MAP bluefin.mov '+process.env.BLUEFIN_EDGE_IP] : [])
]})
let failures = 0
const relay = new Set(['use1-1.relay.n0.iroh.link.', 'usw1-1.relay.n0.iroh.link.'])
async function fresh(link = '') {
  const ctx = await browser.newContext({serviceWorkers:'block',viewport:{width:390,height:844},isMobile:true,hasTouch:true,colorScheme:'dark'})
  await ctx.route('**/*', async route=>{
    const req = route.request(), url = new URL(req.url())
    if (req.method() !== 'GET' || req.postData() || req.headers().cookie || req.headers().authorization) {
      failures++
      return route.abort()
    }
    if (relay.has(url.hostname)) return route.continue()
    if (url.origin !== origin || url.search) return route.abort()
    if (live) return route.continue()
    const file = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (!existsSync(join(site,file))) return route.abort()
    return route.fulfill({path:join(site,file),headers,contentType:mime[extname(file)] || 'application/octet-stream'})
  })
  const page = await ctx.newPage()
  const cdp = await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{protocol:'ctap2',ctap2Version:'ctap2_1',transport:'internal',
    hasResidentKey:true,hasUserVerification:true,isUserVerified:true,automaticPresenceSimulation:true,hasPrf:true,hasHmacSecret:true}})
  page.on('pageerror',()=>failures++)
  page.on('websocket',ws=>{ if(!relay.has(new URL(ws.url()).hostname)) failures++ })
  await page.goto(origin+'/'+link)
  assert(page.url() === origin+'/', 'Launch fragment was not cleared')
  await unlock(page)
  return page
}
async function unlock(page) {
  await page.locator('#unlock').click()
  await page.waitForFunction(()=>!document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
  if (await page.locator('#gate').count()) await page.locator('#unlock').click()
  await page.locator('canvas').first().waitFor({timeout:30000})
  await wait(1200)
  await page.evaluate(async()=>{
    const src = [...document.scripts].find(s=>s.src.endsWith('/boot.js')).src
    globalThis.api = await import(new URL('bluefin_gpui.js',src).href)
  })
}
async function read(page) {
  const decoded = await reader.readBarcodes(new Uint8Array(await page.screenshot()),{tryHarder:true})
  return decoded.find(r=>r.text.startsWith(origin+'/#bluefin-connect='))?.text
}
async function state(page) {
  return page.evaluate(async()=>{
    const s = JSON.parse(await api.webDeviceLinks('{"operation":"status"}',true))
    const libraries = JSON.parse(await api.webLinkedLibraries()).libraries
    return {key:s.invitation?.manualCode, paired:s.peers.length, pending:!!s.pending, issuing:s.issuing, libraries:libraries.length}
  })
}
async function run() {
  const a = await fresh()
  console.log('Empty browser unlocked',await a.evaluate(()=>new URL(document.scripts[0].src).pathname.split('/')[2]))
  await a.context().setOffline(true)
  await a.touchscreen.tap(307,29)
  await wait(750)
  const t = Date.now()
  await a.touchscreen.tap(123,527) // Show my QR code
  let link
  for(let i=0; i<20 && !link;i++) { await wait(110);link=await read(a) }
  assert(link,'No scannable QR on the offline phone screen')
  console.log('Offline phone screen decoded after', Date.now()-t,'ms including capture and decoding')
  await a.context().setOffline(false)
  const initial = await state(a)
  assert(initial.libraries===0 && initial.paired===0 && initial.issuing && initial.key?.length===30, 'Missing local code on fresh profile')
  await a.reload()
  await unlock(a)
  await a.touchscreen.tap(307,29)
  await wait(1600)
  assert(link===await read(a),'Reload did not restore the same invitation')
  console.log('Same QR recovered after closing the issuing document')
  let copied
  if (manual) {
    // Intercept writes inside this disposable page. Never read or write a
    // person's system clipboard, even during the explicit live test.
    await a.evaluate(() => Object.defineProperty(navigator, 'clipboard', {
      value: {async writeText(text) { globalThis.copyForTest = text }}
    }))
    await a.touchscreen.tap(106,600) // Copy pairing code
    await a.waitForFunction(() => Boolean(globalThis.copyForTest), null, {timeout:3000})
    copied = await a.evaluate(() => {
      const text = globalThis.copyForTest
      delete globalThis.copyForTest
      return text
    })
    assert(copied === initial.key, 'Displayed code did not match the invitation')
  }
  if (resume) await a.goto('about:blank')
  const b = await fresh(manual?'':link.slice(origin.length+1))
  if (manual) {
    await b.touchscreen.tap(307,29)
    await wait(900)
    await b.touchscreen.tap(119,585) // Enter code or link
    await wait(500)
    await b.keyboard.insertText(copied.toLowerCase())
    await wait(200)
    await b.keyboard.press('Enter')
    await wait(500)
    await b.touchscreen.tap(118,674) // Connect
  } else await b.keyboard.press('Enter')
  if (resume) {
    await wait(3500)
    const saved = await Promise.race([state(b), wait(1500).then(()=>null)])
    assert(saved?.pending && !saved.paired && !saved.libraries, 'Cannot read the saved request while issuer is closed')
    console.log('Pending request readable while issuer is closed')
    await a.goto(origin+'/')
    await unlock(a)
    console.log('Reopened the issuing profile to Home without revisiting Connect')
  }
  for(let i=0;i<60;i++) {
    await wait(650)
    const rows = await Promise.all([state(a),state(b)]).catch(()=>[])
    if (rows.length===2 && rows.every(r=>r.paired===1 && !r.pending && !r.issuing && !r.libraries)) {
      assert.equal(failures,0)
      console.log(manual?'Manual code':'QR', 'linked two standalone devices, no library before or after')
      return
    }
  }
  throw Error('No reciprocal pairing receipt')
}
try { await run() } catch (e) {
  // Browser errors may contain a URL fragment or an argument.
  console.error(e.name, e.name==='AssertionError' ? e.message.split('\n')[0] : 'Connection test failed', e.stack?.split('\n').find(s=>s.includes('standalone-connect.mjs:'))?.replace(/^.*mjs:/,'line '))
  process.exitCode = 1
} finally { await browser.close() }
