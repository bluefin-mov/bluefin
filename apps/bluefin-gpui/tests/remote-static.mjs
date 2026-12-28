// Opt-in integration. Run with a built static site directory or --live.
// Add --desktop after a staged directory for the isolated gateway check.
// Add --receiver instead to check that a retired standalone URL offers Open Bluefin.
// Every desktop request is intercepted. No gateway or real account is used.
// The two-profile test uses Bluefin's public Connect relays for real signaling. Only the OS screen
// picker and WebAuthn devices are synthetic. Never log codes, SDP, pixels,
// passkeys or peer addresses, even for a failed assertion.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createRequire } from 'node:module'
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { runNativeControl } from './remote-control-fixture.mjs'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
import { brotliDecompressSync } from 'node:zlib'

const { chromium } = createRequire(import.meta.url)('playwright')
const live = process.argv[2] === '--live'
assert(process.argv[2], 'Expected a static site directory or --live')
const root = live ? null : resolve(process.argv[2])
const receiver = process.argv[3] === '--receiver'
const desktop = process.argv[3] === '--desktop'
const appControl = process.argv[3] === '--app-control'
const controlMode = appControl || process.argv[3] === '--control'
const fixtureDir = process.env.BLUEFIN_CONTROL_FIXTURE
let hostContext
let hostUsed = false
if(controlMode) {
  assert(fixtureDir && resolve(fixtureDir) === fixtureDir)
  assert.equal(process.env.BLUEFIN_SYNTHETIC_DESKTOP,'1')
  assert.equal(process.env.DISPLAY, ':91')
  assert(!existsSync('/dev/input'))
}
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
const browser = await chromium.launch({...(controlMode ? {headless:false,channel:'chromium',env:{...process.env,DISPLAY:':92'}} : {}),args: [
  '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader', '--enable-webgl',
  '--ignore-gpu-blocklist', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--disable-vulkan-surface',
  '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'
]})
const result = {site: live ? 'published' : 'staged', chromium: browser.version(), checks: []}
const authenticators = new WeakMap()
const personalPrf = new WeakMap()
const remoteChoices = new WeakMap()
const remoteLabels = new WeakMap()
let stage = 'start', errors = 0, forbidden = 0, connections = 0

function passed(name) { result.checks.push(name) }

function button(page, name) {
  return page.getByRole('button', {name, exact: true})
}

async function fresh(standalone = false, credentials = [], inheritedPrf = null) {
  const contextOptions = {
    serviceWorkers: controlMode ? 'allow' : 'block', viewport: {width: 390, height: 844}, isMobile: true, hasTouch: true, reducedMotion: 'reduce', colorScheme: 'dark'
  }
  let context, desktopPage
  if (appControl && credentials.length && !hostUsed) {
    hostUsed = true
    const executablePath = process.env.BLUEFIN_DESKTOP_APP
    assert(executablePath && resolve(executablePath) === executablePath && existsSync(executablePath))
    const profile = mkdtempSync(join(fixtureDir,'app-profile-'))
    hostContext = context = await chromium.launchPersistentContext(profile, {
      ...contextOptions, executablePath, headless:false, ignoreDefaultArgs:true,
      env:{...process.env, DISPLAY:':91'},
      args:['--remote-debugging-pipe','--user-data-dir='+profile],
    })
    desktopPage = context.pages()[0] || await context.waitForEvent('page', {timeout:10000})
    await desktopPage.waitForLoadState('domcontentloaded')
    assert(await desktopPage.evaluate(() => typeof bluefinDesktop === 'object' &&
      typeof require === 'undefined' && typeof process === 'undefined'))
  } else if(controlMode && credentials.length && !hostUsed) {
    hostUsed = true
    const extension=fileURLToPath(new URL('../desktop/host/extension',import.meta.url))
    const profile=mkdtempSync(join(fixtureDir,'host-profile-'))
    const nativeHost=process.env.BLUEFIN_NATIVE_HOST
    assert(nativeHost && resolve(nativeHost) === nativeHost && existsSync(nativeHost))
    mkdirSync(join(profile,'NativeMessagingHosts'))
    writeFileSync(join(profile,'NativeMessagingHosts/mov.bluefin.remote.json'),JSON.stringify({
      name:'mov.bluefin.remote',description:'Isolated Bluefin input fixture',path:nativeHost,type:'stdio',
      allowed_origins:['chrome-extension://jdchbbamjeagdfobblpbcnpfapoicmbg/'],
    }))
    hostContext=context=await chromium.launchPersistentContext(profile,{...contextOptions,headless:false,channel:'chromium',env:{...process.env,DISPLAY:':91'},args:[
      '--disable-extensions-except='+extension,'--load-extension='+extension,'--enable-unsafe-extension-debugging',
      '--window-position=800,0','--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader','--enable-webgl',
      '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--disable-background-timer-throttling','--disable-renderer-backgrounding',
      '--auto-select-desktop-capture-source=Entire screen',
    ]})
  } else context=await browser.newContext(contextOptions)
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
    if (!receiver && url.pathname === '/remote.html') {
      forbidden++
      return route.abort()
    }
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
  // CDP exports virtual credential keys but omits the authenticator's HMAC
  // secret. Preserve real WebAuthn signatures and UV. Supply the stable
  // second PRF result from a test-only virtual-device provider. If a copied
  // credential has no first result, simulate that result from the same test
  // provider and its requested salt, keeping the profile key stable on reload.
  const secondPrf = inheritedPrf || [...crypto.getRandomValues(new Uint8Array(32))]
  await context.addInitScript(({secondPrf, allowFirstFallback, realCapture}) => {
    if (window !== top) return
    const webauthnCalls = {create:0, get:0}
    for (const method of ['create', 'get']) {
      const request = navigator.credentials[method].bind(navigator.credentials)
      navigator.credentials[method] = async (...args) => {
        if (args[0]?.publicKey) webauthnCalls[method]++
        const credential = await request(...args)
        if (credential && credential.type === 'public-key') {
          const extensions = credential.getClientExtensionResults()
          let first = extensions.prf?.results?.first
          const salt = args[0]?.publicKey?.extensions?.prf?.eval?.first
          if (allowFirstFallback && first?.byteLength !== 32 && salt) {
            first = await crypto.subtle.digest('SHA-256',Uint8Array.from([...secondPrf,...new Uint8Array(salt)]))
            window.screenTest.prfFirstFallbacks++
          }
          Object.defineProperty(credential, 'getClientExtensionResults', {value: () => ({
            ...extensions,
            prf: {...extensions.prf, enabled:true, results:{...extensions.prf?.results,first,
              second: Uint8Array.from(secondPrf).buffer}},
          })})
        }
        return credential
      }
    }
    if(realCapture){
      const counts=window.controlFixtureCounts={sends:0,keys:0,pointers:0}
      const send=RTCDataChannel.prototype.send
      RTCDataChannel.prototype.send=function(...args){counts.sends++;return send.apply(this,args)}
      window.addEventListener('keydown',()=>counts.keys++,true)
      window.addEventListener('pointerdown',()=>counts.pointers++,true)
    }
    const qa = window.screenTest = {picks: 0, peers: [], streams: [], mode: 'allow', webauthnCalls, prfFirstFallbacks:0}
    window.RTCPeerConnection = class extends RTCPeerConnection {
      constructor(...args) {
        super(...args)
        qa.peers.push(this)
      }
    }
    const actualCapture=navigator.mediaDevices?.getDisplayMedia?.bind(navigator.mediaDevices)
    Object.defineProperty(navigator.mediaDevices, 'getDisplayMedia', {value: async options => {
      qa.picks++
      if(realCapture) {const stream=await actualCapture(options);qa.streams.push(stream);qa.audio=options.audio;return stream}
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
  }, {secondPrf, allowFirstFallback:credentials.length > 0, realCapture:controlMode})
  const page = desktopPage || await context.newPage()
  personalPrf.set(page, secondPrf)
  page.setDefaultTimeout(30000)
  page.on('pageerror', () => errors++)
  page.on('websocket', ws => { if (relays.has(new URL(ws.url()).hostname)) connections++ })
  const cdp = await context.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  const {authenticatorId} = await cdp.send('WebAuthn.addVirtualAuthenticator', {options: {protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal',
    hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true, hasHmacSecret: true}})
  authenticators.set(page, {cdp, authenticatorId})
  for (const credential of credentials) await cdp.send('WebAuthn.addCredential', {authenticatorId, credential})
  const assets = new Map()
  page.on('response', response => {
    const file = new URL(response.url()).pathname.split('/').pop()
    if (['bluefin.wasm.br.bin', 'remote.js', 'bluefin_gpui.js'].includes(file)) assets.set(file, response)
  })
  if (standalone) {
    stage = 'retired standalone URL'
    await page.goto(origin + '/remote.html')
    const open = page.getByRole('link', {name:'Open Bluefin', exact:true})
    await open.waitFor()
    assert.equal(await open.getAttribute('href'), '/')
    await page.waitForTimeout(1000)
    assert.equal(assets.size, 0)
    assert.equal(connections, 0)
    assert.equal(await page.locator('#bf-remote, iframe, canvas, #unlock, input, video').count(), 0)
    assert.equal(await button(page, 'View a screen').count(), 0)
    assert.equal(await button(page, 'Share this screen').count(), 0)
    assert.equal(await page.evaluate(() => screenTest.picks), 0)
    return page
  }
  const fromApp = !result.build && !controlMode
  await page.goto(fromApp ? origin + '/#remote' : origin)
  if (fromApp) assert.equal(await page.locator('#gate').count(), 1)
  const build = await page.evaluate(() => new URL([...document.scripts].find(s => s.src.endsWith('/boot.js')).src).pathname.split('/')[2])
  assert.match(build, /^[a-f0-9]{24}$/)
  if (result.build) assert.equal(build, result.build)
  result.build = build
  if (credentials.length) {
    // Existing-key sign-in starts its own WebAuthn request. Never turn a
    // failed retrieval into a second credential by pressing Create afterward.
    await page.locator('#existing').click()
  } else {
    await page.locator('#unlock').click()
    await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    if (await page.locator('#gate').count()) await page.locator('#unlock').click()
  }
  await page.locator('#gate').waitFor({state:'detached',timeout:90000})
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
  if (fromApp) {
    assert.equal(new URL(page.url()).hash, '')
    assert.equal(await page.locator('#bf-remote[open], #connect-dialog[open]').count(), 0)
    assert.equal(await page.evaluate(() => screenTest.picks), 0)
    remoteChoices.set(page, 0)
  } else await remoteShelf(page)
  return page
}


async function clean(page) {
  await page.waitForFunction(() => !document.querySelector('#bf-remote video, #bf-remote iframe, #bf-remote .feed') &&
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

async function remoteShelf(page) {
  assert.equal(new URL(page.url()).pathname, '/')
  await page.touchscreen.tap(344, 802)
  for (let i = 0; i < 15; i++) await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  assert.equal(await page.locator('#bf-remote[open]').count(), 0)
  remoteChoices.set(page,0)
}

async function selectRemote(page, index) {
  if (!remoteChoices.has(page)) await remoteShelf(page)
  const current=remoteChoices.get(page)
  for (let i=current;i<index;i++)await page.keyboard.press('ArrowDown')
  for (let i=current;i>index;i--)await page.keyboard.press('ArrowUp')
  remoteChoices.set(page,index)
  await page.keyboard.press('Enter')
}

async function noRemoteCode(page) {
  assert.equal(new URL(page.url()).pathname, '/')
  assert.equal(await page.locator('#connect-dialog[open], #bf-remote input:not([type=checkbox])').count(), 0)
  assert.equal(await page.getByLabel('Viewer code', {exact:true}).count(), 0)
  assert.equal(await page.getByLabel('Paste viewer code', {exact:true}).count(), 0)
  for (const label of ['Pair with viewer', 'View a screen', 'Share this screen']) {
    assert.equal(await button(page, label).count(), 0)
  }
}

async function reopen(page) {
  // Peer shutdown can finish just before the terminal UI is painted.
  await page.waitForFunction(() => !document.querySelector('#bf-remote') ||
    [...document.querySelectorAll('#bf-remote button')].some(b => b.textContent === 'Return to Bluefin'))
  const back = button(page, 'Return to Bluefin')
  if (await back.count()) await back.click()
  await page.locator('#bf-remote').waitFor({state:'detached'})
}

async function gateway(page) {
  await selectRemote(page, 2)
  await page.getByLabel('HTTPS Desktop stream link').waitFor()
}

async function statusApi(page) {
  await page.evaluate(async () => {
    const boot = [...document.scripts].find(s => s.src.endsWith('/boot.js')).src
    const client = await import(new URL('bluefin_gpui.js', boot).href)
    window.remoteTestStatus = async () => JSON.parse(await client.webDeviceLinks(JSON.stringify({operation:'status'}), true))
    window.remoteTestLibraries = async () => JSON.parse(await client.webLinkedLibraries()).libraries
  })
}

async function linkDevices(viewer, sender) {
  stage = 'Connect device-only invitation'
  await selectRemote(viewer, 1)
  await viewer.locator('#connect-dialog[open]').waitFor()
  await viewer.waitForFunction(() => document.querySelector('#pair-scope')?.value === 'device')
  await viewer.locator('#pair-show').click()
  await viewer.waitForFunction(() => !!document.querySelector('#pair-link')?.value)
  const invitation = await viewer.locator('#pair-link').inputValue()
  assert(invitation.startsWith(origin + '/#bluefin-connect='))
  stage = 'Connect explicit device-only approval'
  await selectRemote(sender, 1)
  await sender.locator('#connect-dialog[open]').waitFor()
  stage = 'Connect input ready'
  await sender.locator('#pair-entry').fill(invitation)
  stage = 'Connect invitation submit'
  await sender.locator('#pair-submit').click()
  // Submitting an entered private link is the explicit Connect approval.
  // The separate accept control is reserved for links launched in the URL.
  await Promise.all([viewer, sender].map(statusApi))
  stage = 'Connect reciprocal device records'
  const labels = await Promise.all([viewer,sender].map(async page => {
    const deadline=Date.now()+60000
    while(Date.now()<deadline) {
      const label=await page.evaluate(async () => {
        try {
          const state=await remoteTestStatus()
          return state.peers.length === 1 && !state.pending && !state.issuing
            ? 'Bluefin '+state.peers[0].id.slice(0,8) : null
        } catch { return null }
      })
      if(typeof label==='string' && /^Bluefin [a-f0-9]{8}$/.test(label))return label
      await page.waitForTimeout(300)
    }
    throw remoteFailure('no-peer')
  }))
  for (const [i,page] of [viewer,sender].entries()) {
    const label=labels[i]
    assert.match(label,/^Bluefin [a-f0-9]{8}$/)
    remoteLabels.set(page,'Linked device')
    assert.equal(await page.evaluate(async () => (await remoteTestLibraries()).length), 0)
    await page.locator('#pair-close').click()
    await page.locator('#connect-dialog').waitFor({state:'hidden'})
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
    remoteChoices.set(page, 1)
    assert.equal(await page.evaluate(() => screenTest.picks), 0)
    await noRemoteCode(page)
  }
}

function remoteFailure(kind) {
  const error = new Error('Remote check failed')
  error.remoteFailure = kind
  return error
}

async function linkedSurface(page, prefix) {
  const expected = prefix + remoteLabels.get(page)
  let handle
  try {
    handle = await page.waitForFunction(({expected,prefix}) => {
      if (document.querySelector('#connect-dialog[open]')) return 'wrong-dialog'
      const dialog=document.querySelector('#bf-remote[open]')
      if (!dialog) return false
      const title = dialog.querySelector('header strong')?.textContent || ''
      if (title === expected || title === 'Sharing your desktop') return 'ready'
      if (title.startsWith(prefix) && /^(iPhone|iPad|Mac|Windows PC|Android|Linux PC|Apple TV|Chromebook|Web browser)$/.test(title.slice(prefix.length))) return 'ready'
      return 'wrong-dialog'
    },{expected,prefix},{timeout:30000})
  } catch { throw remoteFailure('no-peer') }
  const kind=await handle.jsonValue()
  if(kind!=='ready') throw remoteFailure(kind)
}

async function captureReady(page) {
  let handle
  try {
    handle=await page.waitForFunction(()=>{
      const dialog=document.querySelector('#bf-remote[open]')
      if(!dialog)return 'no-peer'
      const text=dialog.textContent
      if (document.querySelector('#bf-hosting') && text.includes('Sharing your desktop')) return 'ready'
      if(text.includes('Remote requires the same personal passkey on both devices.'))return 'denied'
      if(text.includes('Could not reach this device.') || text.includes('other device did not connect in time'))return 'no-peer'
      if(text.includes('could not open') || text.includes('Screen connection ended.') || text.includes('connection is unavailable') || text.includes('Could not establish a direct screen connection.'))return 'transport-unavailable'
      return [...dialog.querySelectorAll('button')].some(b=>b.textContent==='Choose a screen'&&!b.disabled) ? 'ready' : false
    },null,{timeout:60000})
  } catch { throw remoteFailure('no-peer') }
  const kind=await handle.jsonValue()
  if(kind!=='ready')throw remoteFailure(kind)
}

async function pairLinked(viewer, sender) {
  const calls = await Promise.all([viewer,sender].map(page => page.evaluate(() => screenTest.webauthnCalls)))
  stage = 'GPUI select linked device to view'
  assert.equal(remoteChoices.get(viewer), 1)
  await viewer.keyboard.press('Enter')
  await linkedSurface(viewer,'View ')
  await noRemoteCode(viewer)
  stage = 'automatic incoming request on the signed-in peer'
  const picks = await sender.evaluate(() => screenTest.picks)
  // No action on the host. A linked viewer initiates the entire handshake.
  await linkedSurface(sender,'Share with ')
  stage = 'linked personal passkey proof and capture readiness'
  await captureReady(sender)
  assert.equal(await sender.evaluate(() => screenTest.picks), picks)
  await noRemoteCode(sender)
  assert.deepEqual(await Promise.all([viewer,sender].map(page => page.evaluate(() => screenTest.webauthnCalls))),calls)
}

async function control() {
  stage = 'desktop boot and navigation'
  const page = await fresh()
  const field = page.getByLabel('HTTPS Desktop stream link')
  const review = button(page, 'Review connection')
  const connect = button(page, 'Connect to desktop')
  const frame = page.locator('#bf-remote iframe')
  await gateway(page)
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
  await gateway(page)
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

async function activeRemoval(credentials, prf) {
  stage='fresh linked pair for active removal'
  const viewer=await fresh(false,credentials,prf)
  const sender=await fresh(false,credentials,prf)
  await linkDevices(viewer,sender)
  stage = 'active device removal revokes screen session'
  await pairLinked(viewer,sender)
  await button(sender,'Choose a screen').click()
  await pixel(viewer,false)
  await viewer.evaluate(async()=>{
    const boot=[...document.scripts].find(s=>s.src.endsWith('/boot.js')).src
    const client=await import(new URL('bluefin_gpui.js',boot).href)
    const state=await remoteTestStatus()
    if(state.peers.length!==1)throw Error('Synthetic peer missing')
    const updated=JSON.parse(await client.webDeviceLinks(JSON.stringify({operation:'forget',id:state.peers[0].id}),true))
    if(updated.peers.length!==0)throw Error('Synthetic peer was not removed')
  })
  await Promise.all([clean(viewer),clean(sender)])
  const deadline=Date.now()+5000
  let removed=false
  while(Date.now()<deadline){
    removed=await viewer.evaluate(async()=>(await remoteTestStatus()).peers.length===0)
    if(removed)break
    await viewer.waitForTimeout(100)
  }
  assert(removed)
  const picks=await sender.evaluate(()=>screenTest.picks)
  await sender.waitForTimeout(600)
  assert.equal(await sender.evaluate(()=>screenTest.picks),picks)
  passed('forgetting the active linked peer closes both media paths and never resumes capture')
  await Promise.all([viewer.context().close(),sender.context().close()])
}

async function run() {
  stage = 'viewer boot and navigation'
  if (receiver) {
    await fresh(true)
    passed('retired Remote URL exposes Open Bluefin without a viewer, code, capture or connection')
    return
  }
  const viewer = await fresh()
  const {cdp, authenticatorId} = authenticators.get(viewer)
  const {credentials} = await cdp.send('WebAuthn.getCredentials', {authenticatorId})
  assert.equal(credentials.length, 1)
  stage = 'same passkey on independent sender profile'
  const sender = await fresh(false, credentials, personalPrf.get(viewer))
  passed('same virtual passkey, real UV and signatures, with a documented synthetic second PRF on independent profiles')
  stage = 'synthetic personal passkey fixture agreement'
  const senderAuth=authenticators.get(sender)
  const senderCredentials=await senderAuth.cdp.send('WebAuthn.getCredentials',{authenticatorId:senderAuth.authenticatorId})
  result.sameCredential=senderCredentials.credentials.length===1 && senderCredentials.credentials[0].credentialId===credentials[0].credentialId
  result.prfFirstFallbacks=await Promise.all([viewer,sender].map(page=>page.evaluate(()=>screenTest.prfFirstFallbacks)))
  assert(result.sameCredential)
  result.samePersonalProof=true
  for(const role of [0,1]) {
    const proofs=await Promise.all([viewer,sender].map(page=>page.evaluate(async role=>{
      const prefix=new TextEncoder().encode('Bluefin linked screen personal passkey v5\0')
      const context=new Uint8Array(prefix.length+1+3*32)
      context.set(prefix)
      context[prefix.length]=role
      for(let i=0;i<96;i++)context[prefix.length+1+i]=i+1
      const proof=await globalThis.bluefinRemote?.prove(context)
      return proof?[...proof]:null
    },role)))
    const matches=proofs.every(p=>Array.isArray(p)&&p.length===32) && proofs[0].every((v,i)=>v===proofs[1][i])
    proofs.forEach(p=>p?.fill(0))
    result.samePersonalProof&&=matches
  }
  assert(result.samePersonalProof)
  passed('same synthetic credential and personal proof match for both roles, without exposing values')
  await linkDevices(viewer, sender)
  passed('real reciprocal Bluefin Connect device-only pairing without library access')
  stage = 'restore saved Connect device on normal host startup'
  await sender.reload()
  await sender.locator('#unlock').click()
  await sender.locator('#gate').waitFor({state:'detached',timeout:90000})
  await sender.locator('canvas').first().waitFor({state:'visible',timeout:90000})
  // Deliberately skip the Remote page and the test status API on the host.
  const requestedAt = Date.now()
  await pairLinked(viewer, sender)
  result.ownerConnectionMs = Date.now() - requestedAt
  passed('one-sided Remote selection without another pairing, host navigation or passkey prompt')
  stage = 'verified names and live GPUI preview without a screen picker'
  await viewer.waitForFunction(() => /^View (iPhone|iPad|Mac|Windows PC|Android|Linux PC|Apple TV|Chromebook|Web browser)$/.test(document.querySelector('#bf-remote header strong')?.textContent))
  await button(viewer, 'Rename').click()
  await viewer.getByLabel('Name on this device').fill('Studio Mac')
  await button(viewer, 'Save').click()
  await viewer.getByText('View Studio Mac', {exact:true}).waitFor()
  remoteLabels.set(viewer, 'Studio Mac')
  assert.equal(await button(viewer, 'Movies').isDisabled(), true)
  assert.equal(await viewer.locator('#bf-remote canvas.feed').count(), 0)
  await button(sender, 'Show Bluefin preview').click()
  await viewer.waitForFunction(() => {
    const canvas = document.querySelector('#bf-remote canvas.feed')
    if (!canvas || !canvas.width || !canvas.height) return false
    const pixels = canvas.getContext('2d').getImageData(0,0,canvas.width,canvas.height).data
    return pixels.some((c,i) => i%4 !== 3 && c > 100)
  })
  assert.equal(await sender.evaluate(() => screenTest.picks),0)
  passed('personal platform name and local alias, live GPUI pixels without display capture')
  stage = 'same-passkey app control without desktop capture'
  assert.equal(await button(viewer, 'Movies').isDisabled(), true)
  await button(sender, 'Allow Bluefin controls').click()
  const sentAt = Date.now()
  await button(viewer, 'Movies').click()
  await viewer.getByText('Sent to Bluefin • Movies',{ exact:true }).waitFor()
  result.firstActionMs = Date.now() - sentAt
  await sender.getByText('Bluefin Remote • Movies',{ exact:true }).waitFor()
  await button(viewer, 'Play / Pause').click()
  await viewer.getByText('Unavailable right now • Play / Pause',{exact:true}).waitFor()
  await button(viewer, 'Home').click()
  await viewer.getByText('Sent to Bluefin • Home',{ exact:true }).waitFor()
  assert.equal(await sender.evaluate(() => screenTest.picks), 0)
  assert.equal(await viewer.locator('#bf-remote video, #bf-remote iframe').count(), 0)
  passed('direct GPUI Movies and Home commands, no desktop grant, capture or OS input')
  stage = 'Escape before capture and reuse linked pair'
  await viewer.keyboard.press('Escape')
  await sender.locator('#bf-remote').waitFor({state:'detached'})
  await Promise.all([clean(viewer),clean(sender)])
  await reopen(viewer)
  await pairLinked(viewer,sender)
  await viewer.getByText('View Studio Mac', {exact:true}).waitFor()
  passed('Escape revokes pending media and the same linked selections reopen without a code or passkey prompt')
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
      return screenTest.peers.length === 0
    }))
  }
  passed('changing video over passkey-bound Connect with zero RTCPeerConnections, muted and view only')
  stage = 'viewer disconnect'
  await button(viewer, 'Disconnect').click()
  await sender.locator('#bf-remote').waitFor({state:'detached'})
  await Promise.all([clean(viewer), clean(sender)])
  passed('viewer disconnect stops capture and closes both peers')
  stage = 'reopen after disconnect'
  await reopen(viewer)
  await sender.evaluate(() => {screenTest.mode = 'defer'})
  await pairLinked(viewer, sender)
  stage = 'cancel screen picker'
  await button(sender, 'Choose a screen').click()
  await sender.waitForFunction(() => !!screenTest.resume)
  await button(sender, 'Disconnect').click()
  await sender.evaluate(() => screenTest.resume())
  await button(viewer, 'Return to Bluefin').waitFor()
  await Promise.all([clean(viewer), clean(sender)])
  assert(await sender.evaluate(() => screenTest.picks === 2 && screenTest.peers.length === 0))
  passed('cancelled picker stops late stream without opening a peer')

  stage = 'reopen after cancellation'
  await Promise.all([reopen(viewer), reopen(sender)])
  await sender.evaluate(() => {screenTest.mode = 'deny'})
  await pairLinked(viewer, sender)
  stage = 'screen permission denied'
  await button(sender, 'Choose a screen').click()
  await sender.getByText(/No screen shared/).waitFor()
  await button(viewer, 'Return to Bluefin').waitFor()
  await Promise.all([clean(viewer), clean(sender)])
  assert(await sender.evaluate(() => screenTest.picks === 3 && screenTest.peers.length === 0))
  passed('permission denial ends both sessions before media')

  stage = 'reload with linked device selected'
  await reopen(viewer)
  await selectRemote(viewer, 1)
  await linkedSurface(viewer,'View ')
  await noRemoteCode(viewer)
  await viewer.reload()
  await viewer.locator('#unlock').waitFor()
  assert.equal(await viewer.locator('#bf-remote').count(), 0)
  assert(await viewer.evaluate(() => ![localStorage, sessionStorage].some(s => JSON.stringify(s).includes('bfs1-'))))
  passed('reload returns to passkey gate without a Remote invitation or active session')
  assert(connections > 0)
  await Promise.all([viewer.context().close(), sender.context().close()])
  await activeRemoval(credentials,personalPrf.get(viewer))
  stage = 'different personal passkeys on linked devices'
  const first = await fresh()
  const second = await fresh()
  await linkDevices(first, second)
  const firstAuth = authenticators.get(first), secondAuth = authenticators.get(second)
  const [firstKeys, secondKeys] = await Promise.all([firstAuth,secondAuth].map(({cdp,authenticatorId}) =>
    cdp.send('WebAuthn.getCredentials', {authenticatorId})))
  assert.equal(firstKeys.credentials.length,1)
  assert.equal(secondKeys.credentials.length,1)
  assert.notEqual(firstKeys.credentials[0].credentialId,secondKeys.credentials[0].credentialId)
  await second.evaluate(() => {
    window.remotePrompts = 0
    new MutationObserver(records => {
      for (const r of records) for (const el of r.addedNodes) if (el.id === 'bf-remote') remotePrompts++
    }).observe(document.body, {childList:true})
  })
  await first.keyboard.press('Enter')
  await linkedSurface(first,'View ')
  await first.getByText(/Could not verify this device/).waitFor({timeout:60000})
  assert.equal(await second.locator('#bf-remote').count(),0)
  assert.equal(await second.evaluate(() => remotePrompts),0)
  assert.equal(await first.locator('.app-buttons').count(),0)
  await Promise.all([clean(first),clean(second)])
  for (const page of [first,second]) {
    assert.equal(await page.evaluate(() => screenTest.picks),0)
    assert.equal(await page.evaluate(() => screenTest.peers.length),0)
    assert.equal(await page.locator('#bf-remote video, #bf-remote iframe').count(),0)
    await noRemoteCode(page)
  }
  passed('different personal passkeys get no host prompt, app controls, capture or media')
}

try {
  if (controlMode) await runNativeControl({appControl,fresh,authenticators,personalPrf,linkDevices,pairLinked,passed,button,clean,reopen,fixtureDir,stage:v=>{stage=v;console.error('control stage',v)}})
  else if (desktop) await control()
  else await run()
  stage = 'request destinations and runtime errors'
  assert.equal(errors, 0)
  assert.equal(forbidden, 0)
  result.ok = true
} catch (error) {
  result.ok = false
  result.failed = stage
  result.errorName = error.name
  const frame = error.stack?.split('\n').find(line => line.includes('remote-static.mjs:'))
  if (frame) result.errorLocation = frame.replace(/^.*remote-static.mjs:/,'test:').replace(/[^a-z0-9:)]/gi,'')
  if (error.remoteFailure) result.failure = error.remoteFailure
  result.timeout = error.name === 'TimeoutError'
  process.exitCode = 1
} finally {
  await hostContext?.close()
  await browser.close()
  console.log(JSON.stringify({...result, connections, desktopRequests, errors, forbidden}))
}
