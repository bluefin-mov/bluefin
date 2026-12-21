// Exercise a release upgrade with a real cached base, including a corrupt patch.
// node tests/atomic-update.mjs <previous build> <build made with BLUEFIN_PREVIOUS_WASM>
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
const previous = resolve(process.argv[2])
const current = resolve(process.argv[3])
let site = previous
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
  const cdp = await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{protocol:'ctap2',ctap2Version:'ctap2_1',
    transport:'internal',hasResidentKey:true,hasUserVerification:true,isUserVerified:true,
    automaticPresenceSimulation:true,hasPrf:true,hasHmacSecret:true}})

  let full = 0, patches = 0, broken = false, assets = 0
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await ctx.route('**/*', async route => {
    const url = new URL(route.request().url())
    const path = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (url.origin !== origin || !existsSync(join(site,path))) return route.abort()
    if (path.endsWith('bluefin.wasm.bin')) full++
    if (path.endsWith('den-360.webp')) {
      assets++
      if (process.env.BLUEFIN_TEST_SLOW_ROOM === '1') {
        await new Promise(resolve => setTimeout(resolve,150+readFileSync(join(site,path)).length*8/1000))
      }
    }
    if (/update(-[0-9]+)?[.]bin$/.test(path)) {
      patches++
      if (broken) {
        const bytes = readFileSync(join(site,path))
        bytes[9] ^= 1
        return route.fulfill({body:bytes,headers})
      }
    }
    return route.fulfill({path:join(site,path),headers,contentType:types[extname(path)] || 'application/octet-stream'})
  })
  const open = async target => {
    site = target
    await page.goto(origin)
    for (let i = 0; i < 2 && await page.locator('#gate').count(); i++) {
      await page.locator('#unlock').click()
      await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    }
    await page.waitForFunction(() => !document.querySelector('#gate') && document.querySelector('body > canvas'))
    await page.waitForFunction(async () => {
      const cache = await caches.open('bluefin-player-v1')
      const entry = await cache.match('/.bluefin/player')
      return !!entry
    })
  }
  await open(previous)
  assert.equal(full,1)
  await open(current)
  assert.equal(full,1)
  assert.equal(patches,1)
  const room = () => page.evaluate(() => bluefinRoomAsset('den-360.webp').then(bytes => bytes.byteLength))
  const sample = () => page.evaluate(async () => {
    const start = performance.now()
    const bytes = await bluefinRoomAsset('den-360.webp')
    const duration = performance.now()-start
    const first = new Uint8Array(bytes)[0]
    structuredClone(bytes,{transfer:[bytes]})
    return {duration, first}
  })
  const firstRead = sample()
  const meter = page.locator('#room-notice')
  if (process.env.BLUEFIN_TEST_SLOW_ROOM === '1') {
    await meter.waitFor({state:'visible',timeout:4000})
    assert.match(await meter.textContent(), /0 of 1 files.*elapsed/)
  }
  const initial = await firstRead, times = []
  assert.equal(await meter.isVisible(), false)
  for (let i=0;i<15;i++) {
    const trial = await sample()
    assert.equal(trial.first,initial.first)
    times.push(trial.duration)
  }
  console.log('Room resource first and repeat median ms', initial.duration, times.sort((a,b)=>a-b)[7])
  assert.equal(assets,1)
  await open(current)
  assert(await room() > 1000)
  assert.deepEqual([full,patches,assets],[1,1,1])
  console.log('Verified patch, warm player and warm room asset reused')
  await open(previous)
  broken = true
  await open(current)
  assert.deepEqual([full,patches],[3,2])
  assert.deepEqual(errors,[])
  console.log('Corrupt patch recovered with a full verified module')
} finally {
  await browser.close()
}
