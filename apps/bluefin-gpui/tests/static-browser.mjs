// Opt-in integration. A real Chromium WebAuthn authenticator, no accounts or DNS.
// Usage: node tests/static-browser.mjs <static-site build directory>
import { strict as assert } from 'node:assert'
import { createRequire } from 'node:module'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
const root = resolve(process.argv[2])
const rules = readFileSync(join(root,'_headers'),'utf8').split('\n')
const headers = {}
for (const rule of rules.slice(1)) {
  if (!rule.startsWith('  ')) break
  const key = rule.indexOf(':')
  headers[rule.slice(2,key)] = rule.slice(key+1).trim()
}
const origin = 'https://bluefin.mov'
const mime = { '.svg': 'image/svg+xml', '.js': 'text/javascript', '.html': 'text/html', '.css': 'text/css', '.png': 'image/png', '.json': 'application/json' }
const browser = await chromium.launch({ args: [
  '--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader','--enable-webgl',
  '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface'
] })
try {
  const ctx = await browser.newContext({ serviceWorkers: 'block', viewport: {width: 390,height: 844}, isMobile: true, hasTouch: true })
  const page = await ctx.newPage()
  const cdp = await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true,
    hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true, hasHmacSecret: true
  } })
  const invalid = [], received = [], external = new Set(), errors = []
  await ctx.route('**/*', async route => {
    const request = route.request()
    const url = new URL(request.url())
    if (url.origin !== origin) {
      external.add(url.hostname)
      return route.abort()
    }
    const path = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (request.method() !== 'GET' || url.search || request.postData() || request.headers().cookie ||
        request.headers().authorization || !existsSync(join(root,path))) {
      invalid.push(path)
      return route.abort()
    }
    received.push(path)
    await route.fulfill({ path: join(root,path), headers, contentType: mime[extname(path)] || 'application/octet-stream' })
  })
  page.on('pageerror', err => { errors.push(err.message); console.error(err.message.slice(0,280)) })
  page.on('console', m => {
    if (m.type() === 'error' && !m.text().includes('ERR_FAILED')) console.error(m.text().slice(0,220))
  })
  page.setDefaultTimeout(15000)
  await page.goto(origin + '/#bluefin-connect=invalid-fixture-long')
  assert.equal(page.url(), origin + '/')
  assert.equal(external.size,0)
  assert(!received.some(path => path.endsWith('.bin')))
  const unlock = async () => {
    await page.locator('#unlock').click()
    await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    if ((await page.locator('#hint').textContent({timeout:200}).catch(() => ''))?.includes('finish setup')) {
      await page.locator('#unlock').click()
      await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    }
    assert.equal(await page.locator('#notice').allTextContents().then(x => x.join('')), '')
    await page.locator('canvas').first().waitFor({ state: 'visible' })
  }
  try {
    if (process.env.BLUEFIN_QA_CAPTURE) await page.screenshot({path: join(process.env.BLUEFIN_QA_CAPTURE,'gate.png')})
    const capture = async name => {
      if (process.env.BLUEFIN_QA_CAPTURE) await page.screenshot({path: join(process.env.BLUEFIN_QA_CAPTURE, name + '.png'), scale:'css'})
    }
    await page.locator('#about').click()
    assert(await page.locator('#privacy').isVisible())
    await page.keyboard.press('Escape')
    const file = process.env.BLUEFIN_TEST_WEBM
    const localPlayback = async (trigger) => {
      const before = received.length
      const choice = page.waitForEvent('filechooser', {timeout:5000})
      await trigger()
      await (await choice).setFiles(file)
      if (await page.locator('canvas').count()) {
        await page.waitForTimeout(1200)
        await capture('files-in-app')
        await page.touchscreen.tap(74,378)
      }
      await page.waitForFunction(() => [...document.querySelectorAll('video')].some(v =>
        v.src.startsWith('blob:') && v.videoWidth && v.currentTime > 0.5),null,{timeout:7000})
      assert.equal(received.length, before)
      assert(!JSON.stringify(await ctx.storageState()).includes(file.split('/').pop().split('.')[0]))
      await page.keyboard.press('Escape')
      await page.waitForFunction(() => !document.querySelector('video[src^="blob:"]'))
    }
    assert.equal(await page.locator('input[type=file], #open-file').count(), 0)
    assert.equal(await page.locator('#existing').isVisible(), true)
    if (process.env.BLUEFIN_QA_CAPTURE) {
      for (const [width,height,mode] of [[1280,800,'dark'], [1280,800,'light'], [390,844,'dark'],[844,390,'dark'],[320,568,'light']]) {
        await page.setViewportSize({width,height})
        await page.emulateMedia({colorScheme:mode})
        await capture('entry-'+width+'-'+mode)
      }
      await page.setViewportSize({width:390,height:844})
      await page.emulateMedia({colorScheme:'dark'})
    }
    // Cancelled enrollment must leave no saved profile or alternate entry path.
    await page.evaluate(() => Object.defineProperty(navigator.credentials, 'create', {
      configurable: true, value: async () => { throw new DOMException('Cancelled', 'NotAllowedError') }
    }))
    await page.locator('#unlock').click()
    await page.waitForFunction(() => document.querySelector('#notice').textContent.includes('cancelled'))
    assert.equal(await page.evaluate(() => localStorage.getItem('bluefin.browser.v1')), null)
    await page.evaluate(() => delete navigator.credentials.create)
    await unlock()
    // A second browser profile with the same discoverable credential creates
    // fresh encrypted local state, without registering another passkey.
    const first = await page.evaluate(() => {
      const before = JSON.parse(localStorage.getItem('bluefin.browser.v1'))
      localStorage.clear()
      return before
    })
    await page.reload()
    await page.locator('#existing').click()
    await page.locator('canvas').first().waitFor({ state: 'visible' })
    const second = await page.evaluate(() => JSON.parse(localStorage.getItem('bluefin.browser.v1')))
    assert.equal(second.id, first.id)
    assert.notEqual(second.salt, first.salt)
    assert.equal((await cdp.send('WebAuthn.getCredentials',{authenticatorId})).credentials.length,1)
    await page.evaluate(() => bluefinPreferences.setItem('bluefin.gpui.test', 'private-value'))
    await page.waitForFunction(() => JSON.parse(localStorage.getItem('bluefin.browser.v1')).ciphertext.length > 64)
    const saved = await page.evaluate(() => localStorage.getItem('bluefin.browser.v1'))
    assert(!JSON.stringify(await ctx.storageState()).includes('private-value'))
    await page.waitForTimeout(2000)
    await capture('client-phone')
    if (file) await localPlayback(() => page.touchscreen.tap(169, 32))
    await page.setViewportSize({width: 1200, height: 820})
    await page.waitForTimeout(1000)
    if (process.env.BLUEFIN_QA_CAPTURE) await page.screenshot({path: join(process.env.BLUEFIN_QA_CAPTURE,'opened.png')})
    await Promise.all([page.waitForEvent('load'), page.evaluate(() => window.dispatchEvent(new Event('bluefin-lock')))])
    assert.equal(await page.evaluate(() => typeof globalThis.bluefinPreferences),'undefined')
    await unlock()
    assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.test')),'private-value')
    const tampered = await page.evaluate(() => {
      const value = JSON.parse(localStorage.getItem('bluefin.browser.v1'))
      value.ciphertext = (value.ciphertext[0] === 'A' ? 'B' : 'A') + value.ciphertext.slice(1)
      localStorage.setItem('bluefin.browser.v1',JSON.stringify(value))
      return JSON.stringify(value)
    })
    assert.notEqual(tampered,saved)
    await page.reload()
    await page.locator('#unlock').click()
    await page.waitForFunction(() => document.querySelector('#notice')?.textContent)
    assert.equal(await page.evaluate(() => typeof globalThis.bluefinPreferences),'undefined')
    assert.equal(await page.evaluate(() => localStorage.getItem('bluefin.browser.v1')), tampered)
    assert.deepEqual(errors,[])
    assert.deepEqual(invalid,[])
    assert.deepEqual([...external], [], 'An idle profile must not contact a third party')
    console.log('Passkey registration, real GPUI canvas, encrypted write, lock, unlock, tamper rejection passed.')
  } finally {
    console.log('Static GETs', received.length, 'Rejected paths', invalid, 'Blocked remote hosts', [...external])
  }
} finally { await browser.close() }
