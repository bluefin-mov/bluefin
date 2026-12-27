// Exercise faults only in a disposable context with the packaged release.
// node tests/startup-recovery.mjs /absolute/path/to/release
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { homeRead, observeUnlock } from './home-catalog.mjs'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
const site = resolve(process.argv[2])
const origin = 'https://bluefin.mov'
const types = {'.js':'application/javascript','.svg':'image/svg+xml','.html':'text/html','.css':'text/css','.png':'image/png','.woff2':'font/woff2'}
const headers = {}
for (const line of readFileSync(join(site, '_headers'), 'utf8').split('\n').slice(1)) {
  if (!line.startsWith('  ')) break
  const at = line.indexOf(':')
  headers[line.slice(2, at)] = line.slice(at + 1).trim()
}

const browser = await chromium.launch({args:['--enable-unsafe-swiftshader','--use-gl=angle',
  '--use-angle=swiftshader','--enable-webgl','--ignore-gpu-blocklist','--enable-unsafe-webgpu',
  '--enable-features=Vulkan','--disable-vulkan-surface']})
try {
  const ctx = await browser.newContext({serviceWorkers:'block', isMobile:true, hasTouch:true,
    viewport:{width:462,height:822}, colorScheme:'dark'})
  const page = await ctx.newPage()
  const beforeUnlock = await observeUnlock(page)
  const cdp = await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{protocol:'ctap2',ctap2Version:'ctap2_1',
    transport:'internal',hasResidentKey:true,hasUserVerification:true,isUserVerified:true,
    automaticPresenceSimulation:true,hasPrf:true,hasHmacSecret:true}})
  const resumed = []
  let downloads = 0, unexpected = 0, errors = 0
  page.on('pageerror', () => errors++)
  await ctx.route('**/*', async route => {
    const req = route.request()
    const url = new URL(req.url())
    if (url.origin !== origin && await homeRead(req)) return route.abort()
    const path = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (url.origin !== origin || req.method() !== 'GET' || url.search || req.postData() ||
        req.headers().cookie || req.headers().authorization || !existsSync(join(site,path))) {
      unexpected++
      return route.abort()
    }
    // This suite also qualifies hosts without the optional HTTP representation.
    if (path.endsWith('/bluefin.wasm.br.bin')) return route.fulfill({status:404,body:''})
    if (path.endsWith('.wasm.bin')) downloads++
    const part = path.match(/\/player\.(\d+)\.bin$/)
    if (part) resumed.push(Number(part[1]))
    return route.fulfill({path:join(site,path),headers,contentType:types[extname(path)] || 'application/octet-stream'})
  })
  await page.addInitScript(() => {
    const fault = () => sessionStorage.getItem('qa-fault')
    if (fault() === 'hold') {
      const post = Worker.prototype.postMessage
      Worker.prototype.postMessage = function (...args) {
        this.addEventListener('message', ({data}) => {
          if (data instanceof WebAssembly.Module) window.preparedModule = data
        })
        return post.apply(this, args)
      }
      const instantiate = WebAssembly.instantiate
      WebAssembly.instantiate = function (module, imports) {
        window.usedWarmModule = module === window.preparedModule
        return instantiate.call(this, module, imports)
      }
      const verify = navigator.credentials.get.bind(navigator.credentials)
      navigator.credentials.get = async options => {
        await new Promise(resolve => { window.confirmPasskey = resolve })
        return verify(options)
      }
    }
    const get = window.fetch
    let attempt = 0
    window.fetch = async (...args) => {
      const response = await get(...args)
      if (!String(args[0]).endsWith('bluefin.wasm.bin')) return response
      attempt++
      if (fault() === 'interrupt' && attempt === 1) {
        const data = new Uint8Array(await response.arrayBuffer())
        return new Response(new ReadableStream({start(controller) {
          controller.enqueue(data.subarray(0, Math.ceil(data.length / 2)))
        }}))
      }
      if (fault() !== 'corrupt') return response
      const data = new Uint8Array(await response.arrayBuffer())
      data[7] ^= 1 // gzip metadata change is harmless to decode, must fail the pinned hash
      return new Response(data)
    }
    if (fault() === 'compiler') {
      window.Worker = class { constructor() { throw Error('Worker unavailable') } }
      WebAssembly.compileStreaming = () => new Promise(() => {})
    }
    if (fault() === 'storage') Object.defineProperty(window,'caches',{get(){throw Error('Blocked')}})
    if (fault() === 'graphics') WebAssembly.instantiate = () => new Promise(() => {})
  })
  const cache = 'bluefin-player-v1'
  const open = async mode => {
    await page.evaluate(mode => sessionStorage.setItem('qa-fault', mode),mode)
    await page.reload()
    await page.locator('#unlock').click()
    await page.waitForFunction(() => !document.querySelector('#gate') || document.querySelector('#gate').hasAttribute('data-opening') || !document.querySelector('#unlock').disabled)
    if ((await page.locator('#hint').allTextContents()).join('').includes('finish setup')) await page.locator('#unlock').click()
  }
  const ready = async () => {
    await page.waitForFunction(() => !document.querySelector('#gate') &&
        document.querySelector('body > canvas') && document.querySelector('textarea'))
    assert.equal(await page.locator('body > canvas').count(),1)
  }
  await page.goto(origin)
  assert.equal(downloads,0)
  await open('interrupt')
  await page.waitForFunction(() => document.querySelector('#load-progress')?.value === 50)
  await page.waitForFunction(() => /[1-9][0-9.]* (?:KB|MB)\/s/.test(document.querySelector('#unlock')?.textContent))
  await page.waitForFunction(() => /· 0 B\/s/.test(document.querySelector('#unlock')?.textContent))
  if (process.env.BLUEFIN_QA_CAPTURE) await page.screenshot({path:join(process.env.BLUEFIN_QA_CAPTURE,'loading.png')})
  await ready()
  assert.equal(downloads,1)
  await page.evaluate(() => bluefinPreferences.setItem('bluefin.gpui.qa', 'retained'))
  await page.waitForTimeout(250)
  assert(resumed.length && Math.min(...resumed) > 0, 'A stalled download fetched the beginning twice')
  assert.equal(resumed.length,new Set(resumed).size,'A recovery block was downloaded twice')
  console.log('Stalled body resumed with one full request and',resumed.length,'remaining blocks')
  await page.evaluate(() => sessionStorage.setItem('qa-fault','hold'))
  await page.reload()
  await page.waitForFunction(() => window.preparedModule instanceof WebAssembly.Module)
  assert(await page.evaluate(() => !window.usedWarmModule && !window.bluefinPreferences &&
    !window.bluefinConnectStorage && !document.querySelector('canvas') && !!document.querySelector('#gate')))
  assert.equal(downloads,1)
  await page.locator('#unlock').click()
  await page.waitForFunction(() => window.confirmPasskey)
  assert(await page.evaluate(() => !window.bluefinPreferences && !window.bluefinConnectStorage &&
    !document.querySelector('canvas') && !!document.querySelector('#gate')))
  await page.evaluate(() => window.confirmPasskey())
  await ready()
  assert(await page.evaluate(() => window.usedWarmModule))
  assert.equal(downloads,1)
  console.log('Cached player compiled before the tap and reused only after verification')
  await open('compiler')
  await ready()
  assert.equal(downloads,1)
  console.log('Warm launch without a second network transfer, streaming compiler stall recovered')
  await page.evaluate(async name => {
    const store = await caches.open(name)
    const keys = await store.keys()
    if (keys.length !== 1) throw Error('Unexpected cache entries')
    const response = await store.match(keys[0])
    const bytes = new Uint8Array(await response.arrayBuffer())
    bytes[7] ^= 1
    await store.put(keys[0],new Response(bytes,{headers:response.headers}))
  },cache)
  // Home advances its carousel on successful launch and saves that preference.
  const before = await page.evaluate(() => localStorage.getItem('bluefin.browser.v1'))
  assert(before)
  await open('corrupt')
  await page.getByRole('button',{name:'Try again'}).waitFor()
  assert.equal(downloads,3)
  assert.equal(await page.locator('canvas').count(),0)
  assert(await page.evaluate(old => localStorage.getItem('bluefin.browser.v1') === old, before), 'Failed startup modified profile')
  await page.evaluate(() => sessionStorage.removeItem('qa-fault'))
  await page.getByRole('button',{name:'Try again'}).click()
  await ready()
  assert.equal(downloads,4)
  console.log('Corrupt cache and responses rejected before execution, retry kept encrypted profile')
  await open('storage')
  await ready()
  assert.equal(downloads,5)
  console.log('Cache unavailable, loaded from verified download')
  await page.waitForTimeout(250)
  await open('storage')
  await ready()
  assert.equal(downloads,5, 'The verified public fallback must survive a reload without CacheStorage')
  await open('graphics')
  await page.getByRole('button',{name:'Reload',exact:true}).waitFor()
  assert.match(await page.locator('#notice').innerText(),/graphics/)
  await page.evaluate(() => sessionStorage.removeItem('qa-fault'))
  await Promise.all([page.waitForEvent('load'), page.getByRole('button',{name:'Reload',exact:true}).click()])
  await page.locator('#unlock').click()
  await ready()
  assert(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.qa') === 'retained'))
  // Home can still be requesting catalogue rows when the last frame
  // arrives. Stop new requests and drain those callbacks before closing.
  await ctx.setOffline(true)
  await ctx.unrouteAll({behavior:'wait'})
  assert.equal(unexpected,0)
  assert.deepEqual(beforeUnlock, [])
  assert.equal(errors,0)
  console.log('Hung startup offered reload, saved passkey and graphics recovered')
} finally {
  await browser.close()
}
