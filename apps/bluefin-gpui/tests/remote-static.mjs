// Opt-in integration. Run with a built static site directory or --live.
// Add --desktop after a staged directory for the isolated gateway check.
// Add --receiver instead for the standalone native-viewer page and a GPUI sender.
// Every desktop request is intercepted. No gateway or real account is used.
// The two-profile test uses Bluefin's public Connect relays for real signaling. Only the OS screen
// picker and WebAuthn devices are synthetic. Never log codes, SDP, pixels,
// passkeys or peer addresses, even for a failed assertion.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createRequire } from 'node:module'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
import { brotliDecompressSync } from 'node:zlib'

const { chromium } = createRequire(import.meta.url)('playwright')
const live = process.argv[2] === '--live'
assert(process.argv[2], 'Expected a static site directory or --live')
const root = live ? null : resolve(process.argv[2])
const receiver = process.argv[3] === '--receiver'
const desktop = process.argv[3] === '--desktop'
assert(!desktop || !live, 'Desktop checks require a staged package')
const desk = 'https://desk.example:8443'
const stream = desk + '/stream.html?hostId=4294967295&appId=0'
let approved = false, desktopRequests = 0
const origin = 'https://bluefin.mov'
const relays = new Set(['use1-1.relay.n0.iroh.link', 'usw1-1.relay.n0.iroh.link'])
const headers = {}
if (root) for (const rule of readFileSync(join(root, '_headers'), 'utf8').split('\n').slice(1)) {
  if (!rule.startsWith('  ')) break
  const i = rule.indexOf(':')
  headers[rule.slice(2, i)] = rule.slice(i+1).trim()
}

const mime = {
  '.js': 'text/javascript', '.html': 'text/html', '.css': 'text/css',
  '.png': 'image/png', '.json': 'application/json', '.woff2': 'font/woff2',
  '.svg': 'image/svg+xml', '.webmanifest': 'application/manifest+json'
}
const browser = await chromium.launch({args: [
  '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader', '--enable-webgl',
  '--ignore-gpu-blocklist', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--disable-vulkan-surface',
  '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'
]})
const result = {site: live ? 'published' : 'staged', chromium: browser.version(), checks: []}
let stage = 'start', errors = 0, forbidden = 0, connections = 0

function passed(name) { result.checks.push(name) }

function button(page, name) {
  return page.getByRole('button', {name, exact: true})
}

async function fresh(standalone = false) {
  const context = await browser.newContext({
    serviceWorkers: 'block', viewport: {width: 390, height: 844}, isMobile: true, hasTouch: true, reducedMotion: 'reduce', colorScheme: 'dark'
  })
  await context.route('**/*', async route => {
    const req = route.request()
    const url = new URL(req.url())
    if (req.method() !== 'GET' || req.postData() || req.headers().authorization || req.headers().cookie) {
      forbidden++
      return route.abort()
    }
    if (desktop && (url.hostname.endsWith('.example') || url.pathname === '/stream.html')) {
      desktopRequests++
      if (!approved || desktopRequests !== 1 || req.url() !== stream || req.headers().referer ||
          !req.isNavigationRequest()) {
        forbidden++
        return route.abort()
      }
      return route.fulfill({contentType: 'text/html', body: '<input aria-label="Desktop input">'})
    }
    if (!desktop && url.protocol === 'https:' && relays.has(url.hostname) && url.pathname === '/ping' && !url.search) return route.continue()
    // Block background catalogue and artwork reads. No outside provider accounts.
    if (url.origin !== origin || url.search) return route.abort()
    if (live) return route.continue()
    const file = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (!existsSync(join(root, file))) return route.abort()
    // Playwright route.fulfill supplies decoded bytes, as on the public edge.
    if (file.endsWith('.br.bin')) return route.fulfill({
      body: brotliDecompressSync(readFileSync(join(root, file))),
      headers: {...headers, 'Content-Encoding': 'br'}, contentType: 'application/wasm'
    })
    return route.fulfill({path: join(root, file), headers, contentType: mime[extname(file)] || 'application/octet-stream'})
  })
  await context.routeWebSocket(url => desktop || url.protocol !== 'wss:' || !relays.has(url.hostname), ws => {
    forbidden++
    ws.close()
  })
  await context.addInitScript(() => {
    if (window !== top) return
    const qa = window.screenTest = {picks: 0, peers: [], streams: [], mode: 'allow'}
    window.RTCPeerConnection = class extends RTCPeerConnection {
      constructor(...args) {
        super(...args)
        qa.peers.push(this)
      }
    }
    Object.defineProperty(navigator.mediaDevices, 'getDisplayMedia', {value: async options => {
      qa.picks++
      if (qa.mode === 'deny') throw new DOMException('Denied', 'NotAllowedError')
      const canvas = document.createElement('canvas')
      canvas.width = 320
      canvas.height = 180
      const context = canvas.getContext('2d')
      const stream = canvas.captureStream(30)
      qa.streams.push(stream)
      qa.audio = options.audio
      const timer = setInterval(() => {
        if (!stream.active) return clearInterval(timer)
        context.fillStyle = qa.changed ? '#ed3179' : '#12dc81'
        context.fillRect(0, 0, 320, 180)
      }, 33)
      if (qa.mode === 'defer') await new Promise(resolve => {qa.resume = resolve})
      return stream
    }})
  })
  const page = await context.newPage()
  page.setDefaultTimeout(30000)
  page.on('pageerror', () => errors++)
  page.on('websocket', ws => { if (relays.has(new URL(ws.url()).hostname)) connections++ })
  const cdp = await context.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', {options: {protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal',
    hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true, hasHmacSecret: true}})
  const assets = new Map()
  page.on('response', response => {
    const file = new URL(response.url()).pathname.split('/').pop()
    if (['bluefin.wasm.br.bin', 'remote.js', 'bluefin_gpui.js'].includes(file)) assets.set(file, response)
  })
  if (standalone) {
    stage = 'standalone consent'
    await page.goto(origin + '/remote.html')
    await page.evaluate(() => document.querySelector('button').click())
    assert.equal(assets.size, 0)
    assert.equal(connections, 0)
    assert.equal(await page.locator('#bf-remote, iframe, canvas, #unlock').count(), 0)
    assert(await button(page, 'View a screen').isEnabled())
    return page
  }
  await page.goto(origin)
  const build = await page.evaluate(() => new URL([...document.scripts].find(s => s.src.endsWith('/boot.js')).src).pathname.split('/')[2])
  assert.match(build, /^[a-f0-9]{24}$/)
  if (result.build) assert.equal(build, result.build)
  result.build = build
  await page.locator('#unlock').click()
  await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
  if (await page.locator('#gate').count()) await page.locator('#unlock').click()
  await page.locator('canvas').first().waitFor({state: 'visible', timeout: 90000})
  for (const [name, file] of [['remote', 'remote.js'], ['bindings', 'bluefin_gpui.js'], ['wasm', 'bluefin.wasm.br.bin']]) {
    const response = assets.get(file)
    assert(response?.ok() && response.url().startsWith(origin+'/assets/'+build+'/'))
    const digest = bytes => createHash('sha256').update(bytes).digest('hex')
    const hash = name === 'wasm'
      ? Buffer.from(await page.evaluate(async () => {
        // Read the verified player from its public asset cache. Large
        // responses can be evicted from Chromium's inspector buffer.
        const entry = await caches.match('/.bluefin/player')
        let bytes = await entry.arrayBuffer()
        if (new Uint8Array(bytes)[0] === 0x1f) {
          const gzip = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))
          bytes = await new Response(gzip).arrayBuffer()
        }
        return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)))
      })).toString('hex')
      : digest(await response.body())
    assert.match(hash, /^[a-f0-9]{64}$/)
    if (root) {
      const packaged = readFileSync(join(root, new URL(response.url()).pathname))
      assert.equal(hash, digest(name === 'wasm' ? brotliDecompressSync(packaged) : packaged))
    }
    const key = name+'Sha256'
    if (result[key]) assert.equal(hash, result[key])
    result[key] = hash
  }
  await page.waitForTimeout(1400)
  // Fresh portrait layout, More → Remote → Open Remote on the rendered GPUI canvas.
  await page.touchscreen.tap(344, 802)
  for (let i = 0; i < 15; i++) await page.keyboard.press('ArrowDown')
  for (const key of ['Enter', 'ArrowDown', 'Enter']) await page.keyboard.press(key)
  await page.locator('#bf-remote[open]').waitFor()
  assert.equal(await page.locator('#bf-remote iframe').count(), 0)
  return page
}

async function pair(viewer, sender) {
  stage = 'invitation'
  await button(viewer, 'View a screen').click()
  const input = viewer.getByLabel('Viewer code')
  stage = 'viewer code generation'
  await input.waitFor({timeout: 60000})
  const code = await input.inputValue()
  assert(/^bfs1-[A-Za-z0-9_-]{128}$/.test(code))
  stage = 'reject game code'
  const picks = await sender.evaluate(() => screenTest.picks)
  await button(sender, 'Share this screen').click()
  const field = sender.getByLabel('Paste viewer code')
  await field.fill('bfg1-'+'x'.repeat(128))
  await button(sender, 'Pair with viewer').click()
  await sender.getByText(/Game, watch and device codes/).waitFor()
  stage = 'pairing'
  await field.fill(code)
  await button(sender, 'Pair with viewer').click()
  await button(sender, 'Choose a screen').waitFor({timeout: 60000})
  assert.equal(await sender.evaluate(() => screenTest.picks), picks)
  assert.equal(await field.count(), 0)
  await input.waitFor({state: 'detached'})
}

async function clean(page) {
  await page.waitForFunction(() => !document.querySelector('#bf-remote video, #bf-remote iframe') &&
    screenTest.streams.every(s => !s.active) && screenTest.peers.every(p => p.signalingState === 'closed'), null, {timeout: 5000})
}

async function pixel(viewer, changed) {
  await viewer.waitForFunction(changed => {
    const video = document.querySelector('#bf-remote video')
    if (!video || !video.videoWidth || video.currentTime<=0 || video.paused) return false
    const ctx = document.createElement('canvas').getContext('2d')
    ctx.drawImage(video, 0, 0)
    const [r, g] = ctx.getImageData(16, 16, 1, 1).data
    return changed ? r > 180 && g < 90 : r < 70 && g > 165
  }, changed)
}

async function reopen(page) {
  const back = button(page, 'Return to Bluefin')
  if (await back.count()) await back.click()
  await page.locator('#bf-remote').waitFor({state: 'detached'})
  await page.keyboard.press('Enter')
  await button(page, 'View a screen').waitFor()
}

async function control() {
  stage = 'desktop boot and navigation'
  const page = await fresh()
  const field = page.getByLabel('HTTPS Desktop stream link')
  const review = button(page, 'Review connection')
  const connect = button(page, 'Connect to desktop')
  const frame = page.locator('#bf-remote iframe')
  const enter = button(page, 'Control my computer')
  await enter.click()
  await field.waitFor()
  passed('fresh passkey and compiled GPUI desktop entry')

  stage = 'reject invalid desktop links'
  for (const bad of [
    stream.replace('https:', 'http:'),
    stream.replace(desk, origin),
    stream.replace(desk, 'https://127.0.0.1'),
    stream.replace(desk, 'https://user@desk.example'),
    stream.replace('4294967295', '4294967296'),
    stream.replace('appId=0', 'appId=01'),
    stream + '&token=invalid',
    stream + '#fragment',
  ]) {
    await field.fill(bad)
    await review.click()
    assert.equal(await connect.count(), 0)
    assert.equal(await field.inputValue(), bad)
    assert.match(await page.locator('#bf-remote [role=status]').textContent(), /Use HTTPS/)
  }
  passed('compiled review rejects eight malformed or unsafe links')

  stage = 'change reviewed address'
  const previous = 'https://old.example'
  await field.fill(stream.replace(desk, previous))
  await review.click()
  await page.getByText(previous, {exact: true}).waitFor()
  await button(page, 'Change address').click()
  assert.equal(await field.inputValue(), '')
  assert.equal(await connect.count(), 0)
  await field.fill(stream)
  await review.click()
  await page.getByText(desk, {exact: true}).waitFor()
  assert.equal(await page.locator('#bf-remote a').getAttribute('href'), desk + '/')
  await connect.evaluate(b => b.click())
  assert.equal(await frame.count(), 0)
  assert.equal(desktopRequests, 0)
  passed('address change clears review and untrusted click cannot connect')

  stage = 'sandboxed desktop'
  approved = true
  await connect.click()
  const input = page.frameLocator('#bf-remote iframe').getByLabel('Desktop input')
  await input.click({timeout: 8000})
  await page.keyboard.press('A')
  assert.equal(await input.inputValue(), 'A')
  assert.equal(desktopRequests, 1)
  assert.equal(await frame.getAttribute('src'), stream)
  assert.equal(await frame.getAttribute('sandbox'), 'allow-scripts allow-same-origin allow-pointer-lock')
  assert.equal(await frame.getAttribute('referrerpolicy'), 'no-referrer')
  const policy = (await frame.getAttribute('allow')).split(';').map(rule => rule.trim())
  for (const name of ['camera', 'microphone', 'display-capture', 'clipboard-read', 'clipboard-write',
                      'fullscreen', 'publickey-credentials-get', 'publickey-credentials-create']) {
    assert(policy.includes(name + " 'none'"))
  }
  passed('one intercepted HTTPS navigation after consent, sandbox and focused keyboard input')

  stage = 'desktop disconnect and cancellation'
  approved = false
  await button(page, 'Disconnect').click()
  await page.locator('#bf-remote').waitFor({state: 'detached'})
  assert.equal(page.frames().length, 1)
  await reopen(page)
  await enter.click()
  assert.equal(await field.inputValue(), '')
  await field.fill(stream)
  await review.click()
  await connect.waitFor()
  await page.keyboard.press('Escape')
  await page.locator('#bf-remote').waitFor({state: 'detached'})
  assert.equal(desktopRequests, 1)
  assert.equal(page.frames().length, 1)
  assert(await page.evaluate(() => screenTest.peers.length === 0 && screenTest.picks === 0 &&
    ![localStorage, sessionStorage].some(s => JSON.stringify(s).includes('desk.example'))))
  passed('disconnect destroys the frame and cancelling another review never reconnects')
}

async function run() {
  stage = 'viewer boot and navigation'
  const viewer = await fresh(receiver)
  stage = 'sender boot and navigation'
  const sender = await fresh()
  passed(receiver ? 'standalone consent and fresh GPUI sender' : 'two fresh passkeys and GPUI navigation')
  await pair(viewer, sender)
  passed('Connect invitation, wrong-code rejection and capture consent')
  stage = 'receive video'
  await button(sender, 'Choose a screen').click()
  await pixel(viewer, false)
  stage = 'changed video frame'
  await sender.evaluate(() => {screenTest.changed = true})
  await pixel(viewer, true)
  assert(await viewer.evaluate(() => document.querySelector('#bf-remote video').muted))
  assert(await sender.evaluate(() => screenTest.picks === 1 && !screenTest.audio))
  for (const page of [viewer, sender]) {
    assert(await page.evaluate(() => {
      const [peer] = screenTest.peers
      return screenTest.peers.length === 1 && peer.connectionState === 'connected' &&
        !peer.sctp && !peer.getConfiguration().iceServers.length
    }))
  }
  passed('real direct WebRTC, changing synthetic pixels, muted and view only')
  stage = 'viewer disconnect'
  await button(viewer, 'Disconnect').click()
  await button(sender, 'Return to Bluefin').waitFor()
  await Promise.all([clean(viewer), clean(sender)])
  passed('viewer disconnect stops capture and closes both peers')
  if (receiver) {
    assert.equal(await viewer.locator('iframe, canvas, #unlock').count(), 0)
    assert.equal(await button(viewer, 'Control my computer').count(), 0)
    assert.equal(await button(viewer, 'Share this screen').count(), 0)
    assert.equal(await viewer.evaluate(() => screenTest.picks), 0)
    const before = connections
    await viewer.reload()
    await button(viewer, 'View a screen').waitFor()
    assert.equal(await viewer.locator('#bf-remote').count(), 0)
    assert.equal(connections, before)
    passed('standalone receiver never opens a library, requests capture or resumes on reload')
    return
  }
  stage = 'reopen after disconnect'
  await Promise.all([reopen(viewer), reopen(sender)])
  await sender.evaluate(() => {screenTest.mode = 'defer'})
  await pair(viewer, sender)
  stage = 'cancel screen picker'
  await button(sender, 'Choose a screen').click()
  await sender.waitForFunction(() => !!screenTest.resume)
  await button(sender, 'Disconnect').click()
  await sender.evaluate(() => screenTest.resume())
  await button(viewer, 'Return to Bluefin').waitFor()
  await Promise.all([clean(viewer), clean(sender)])
  assert(await sender.evaluate(() => screenTest.picks === 2 && screenTest.peers.length === 1))
  passed('cancelled picker stops late stream without opening a peer')

  stage = 'reopen after cancellation'
  await Promise.all([reopen(viewer), reopen(sender)])
  await sender.evaluate(() => {screenTest.mode = 'deny'})
  await pair(viewer, sender)
  stage = 'screen permission denied'
  await button(sender, 'Choose a screen').click()
  await sender.getByText(/No screen shared/).waitFor()
  await button(viewer, 'Return to Bluefin').waitFor()
  await Promise.all([clean(viewer), clean(sender)])
  assert(await sender.evaluate(() => screenTest.picks === 3 && screenTest.peers.length === 1))
  passed('permission denial ends both sessions before media')

  stage = 'reload with invitation outstanding'
  await reopen(viewer)
  await button(viewer, 'View a screen').click()
  await viewer.getByLabel('Viewer code').waitFor({timeout: 60000})
  await viewer.reload()
  await viewer.locator('#unlock').waitFor()
  assert.equal(await viewer.locator('#bf-remote').count(), 0)
  assert(await viewer.evaluate(() => ![localStorage, sessionStorage].some(s => JSON.stringify(s).includes('bfs1-'))))
  passed('reload returns to passkey gate without a stored invitation')
  assert(connections > 0)
}

try {
  if (desktop) await control()
  else await run()
  stage = 'request destinations and runtime errors'
  assert.equal(errors, 0)
  assert.equal(forbidden, 0)
  result.ok = true
} catch (error) {
  result.ok = false
  result.failed = stage
  result.timeout = error.name === 'TimeoutError'
  process.exitCode = 1
} finally {
  await browser.close()
  console.log(JSON.stringify({...result, connections, desktopRequests, errors, forbidden}))
}
