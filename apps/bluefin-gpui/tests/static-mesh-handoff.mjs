// Opt-in real relay integration for the --static-site build. Run with Node 24+,
// Playwright Chromium, zxing-wasm 2, OpenSSL, and the same candidate environment
// as ferrofin-api/tests/mesh_restore_process.rs. Set BLUEFIN_TEST_SERVER_BINARY,
// BLUEFIN_TEST_SERVER_SHA256 and BLUEFIN_TEST_RELAY_URL. BLUEFIN_TEST_FFMPEG
// and BLUEFIN_TEST_FFPROBE may point to local test tools.
// node tests/static-mesh-handoff.mjs <static-site build directory>
// BLUEFIN_LIVE_RELEASE=1 runs the same synthetic test on the verified public
// release. Only the built-in fixture and freshly generated identities are used.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { createHash, X509Certificate } from 'node:crypto'
import { createSocket } from 'node:dgram'
import { once } from 'node:events'
import { copyFileSync, createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync,
  readdirSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:https'
import { createRequire } from 'node:module'
import { createServer as tcpServer } from 'node:net'
import { tmpdir } from 'node:os'
import { extname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as wait } from 'node:timers/promises'

const require = createRequire(import.meta.url)
const { chromium } = require('playwright')
const reader = require('zxing-wasm/reader')
reader.prepareZXingModule({ overrides: {
  wasmBinary: readFileSync(require.resolve('zxing-wasm/reader/zxing_reader.wasm'))
} })

const env = process.env
const live = env.BLUEFIN_LIVE_RELEASE === '1'
// The fixture owner always supplies the first full enrollment invitation.
// For both later links, optionally exercise the in-page short-code flow.
const useShortCode = env.BLUEFIN_TEST_SHORT_WEB === '1'
const site = resolve(process.argv[2])
const relay = env.BLUEFIN_TEST_RELAY_URL
const allowed = ['https://use1-1.relay.n0.iroh.link./', 'https://usw1-1.relay.n0.iroh.link./']
assert(allowed.includes(relay), 'Choose a test relay from the static site allowlist')
const policy = JSON.parse(readFileSync(join(site, 'mesh-policy.json')))
assert(policy.enabled && !policy.directory && policy.relays.includes(relay))
assert(policy.relays.every(url => allowed.includes(url)))
const candidate = resolve(env.BLUEFIN_TEST_SERVER_BINARY)
const hash = createHash('sha256')
for await (const chunk of createReadStream(candidate)) hash.update(chunk)
assert.equal(hash.digest('hex'), env.BLUEFIN_TEST_SERVER_SHA256)

const fixture = new URL('../../bluefin-apple/Resources/Preview/BluefinOceanStudy.mp4', import.meta.url)
const expected = [...readFileSync(fixture).subarray(0, 64)]
const user = 'restore-fixture-admin'
const password = crypto.randomUUID()
const accountOrigin = 'https://bluefin-restore.test'
let server, db, base, browser, worker, origin, token = ''
let stage = 'server startup'
const failures = []

async function until(check, ms = 30000) {
  const deadline = Date.now() + ms
  do {
    if (await check()) return
    await wait(500)
  } while (Date.now() < deadline)
  throw Error('Timed out during ' + stage)
}

// Bootstrap only. No HTTP session, password or local server address goes to a browser.
async function admin(method, path, body, status = 200) {
  const response = await fetch(base + path, {
    method, redirect: 'error', signal: AbortSignal.timeout(20000),
    headers: {
      Origin: accountOrigin, 'Content-Type': 'application/json',
      Authorization: 'MediaBrowser Client="mesh-fixture", Device="fixture", DeviceId="restore-http-admin", Version="1", Token="' + token + '"'
    },
    body: JSON.stringify(body)
  })
  assert.equal(response.status, status, method + ' ' + path.split('?')[0])
  if (status !== 204) return response.json()
}

async function startFixture() {
  for (const dir of ['data', 'config', 'cache', 'web', 'identity', 'movies']) {
    mkdirSync(join(root, dir), { mode: 0o700 })
  }
  const tcp = tcpServer().listen(0, '127.0.0.1')
  await once(tcp, 'listening')
  const port = tcp.address().port
  base = 'http://127.0.0.1:' + port
  const udp = createSocket('udp4')
  udp.bind(0, '127.0.0.1')
  await once(udp, 'listening')
  writeFileSync(join(root, 'config/network.json'), JSON.stringify({ AutoDiscovery: false, EnableRemoteAccess: true }))
  writeFileSync(join(root, 'mesh.json'), JSON.stringify({
    secret_seed_file: join(root, 'identity/key'), bind_address: '127.0.0.1:' + udp.address().port,
    relay_urls: [relay], allow_experimental_pqc: true
  }))
  tcp.close()
  udp.close()
  server = spawn(candidate, [], { cwd: root, stdio: ['ignore', 'pipe', 'ignore'], env: {
    PATH: env.PATH, TMPDIR: root, FERROFIN_BIND_ADDR: '127.0.0.1', FERROFIN_PORT: String(port),
    FERROFIN_DATA_DIR: join(root, 'data'), FERROFIN_CONFIG_DIR: join(root, 'config'),
    FERROFIN_CACHE_DIR: join(root, 'cache'), FERROFIN_WEB_DIR: join(root, 'web'),
    FERROFIN_ADMIN_USER: user, FERROFIN_ADMIN_PASSWORD: password, FERROFIN_LOG_FORMAT: 'json',
    FERROFIN_SERVER_NAME: 'mesh-restore-' + crypto.randomUUID(), FERROFIN_PUBLISHED_URL: accountOrigin,
    FERROFIN_STUDIOS_REPO_URL: 'http://127.0.0.1:9', FERROFIN_MUSICBRAINZ_URL: 'http://127.0.0.1:9',
    FERROFIN_FFMPEG_PATH: env.BLUEFIN_TEST_FFMPEG, FERROFIN_FFPROBE_PATH: env.BLUEFIN_TEST_FFPROBE,
    BLUEFIN_MESH_CONNECT_CONFIG: join(root, 'mesh.json')
  } })
  let ready = false, failed = false
  server.once('error', () => { failed = true })
  createInterface({ input: server.stdout }).on('line', line => {
    if (line.includes('ferrofin-server ready')) ready = true
  })
  await until(() => {
    assert(!failed && server.exitCode === null, 'Candidate failed to start')
    return ready
  }, 60000)
  token = (await admin('POST', '/Users/AuthenticateByName', { Username: user, Pw: password })).AccessToken
  assert(token)
  db = new DatabaseSync(join(root, 'data/ferrofin.db'), { readOnly: true, timeout: 2000 })
  stage = 'fixture library scan'
  copyFileSync(fixture, join(root, 'movies/Bluefin Relay Fixture.mp4'))
  const query = new URLSearchParams({
    name: 'Relay Fixture', collectionType: 'movies', paths: join(root, 'movies'), refreshLibrary: 'true'
  })
  await admin('POST', '/Library/VirtualFolders?' + query, { LibraryOptions: {
    EnableRealtimeMonitor: false, EnableInternetProviders: false,
    EnableChapterImageExtraction: false, EnableTrickplayImageExtraction: false,
    TypeOptions: [{ Type: 'Movie', MetadataFetchers: [], ImageFetchers: [] }]
  } }, 204)
  await until(async () => (await admin('GET', '/Items?Recursive=true&IncludeItemTypes=Movie&Limit=20'))
    .Items.some(item => item.Name === 'Bluefin Relay Fixture'))
  const invite = await admin('POST', '/Bluefin/Accounts/Mesh/Invite', {
    intent: 'device_connect', includeImages: false, lifetimeSeconds: 300
  })
  assert(invite.code && invite.singleUse && invite.intent === 'device_connect')
  return invite.code
}

function checkGrants(count, revoked = 0) {
  const row = db.prepare("SELECT count(*) sessions, count(distinct UserId) accounts, " +
    "count(distinct DevicePublicKey) keys, sum(Revoked) revoked, " +
    "(SELECT count(*) FROM BluefinDeviceAccess WHERE State='consumed') consumed, " +
    "(SELECT count(*) FROM BluefinDeviceAccess WHERE State IN ('pending','approved')) pending " +
    "FROM BluefinMeshSessions").get()
  assert.deepEqual({ ...row }, { sessions: count, accounts: 1, keys: count, revoked, consumed: count - 1, pending: 0 })
}

// Playwright handles normal static requests. Worker registration bypasses those routes,
// so expose only the shipped media worker on loopback with a test-only certificate.
const headers = {}
for (const rule of readFileSync(join(site, '_headers'), 'utf8').split('\n').slice(1)) {
  if (!rule.startsWith('  ')) break
  const colon = rule.indexOf(':')
  headers[rule.slice(2, colon)] = rule.slice(colon + 1).trim()
}
const mime = { '.svg': 'image/svg+xml', '.js': 'text/javascript', '.html': 'text/html',
  '.css': 'text/css', '.png': 'image/png', '.json': 'application/json', '.woff2': 'font/woff2' }

async function serveLocalWorker() {
  const key = join(root, 'tls.key'), cert = join(root, 'tls.crt')
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
    '-subj', '/CN=localhost', '-addext', 'subjectAltName=DNS:localhost', '-keyout', key, '-out', cert],
    { stdio: 'ignore' })
  const spki = new X509Certificate(readFileSync(cert)).publicKey.export({ type: 'spki', format: 'der' })
  worker = createServer({ key: readFileSync(key), cert: readFileSync(cert) }, (req, res) => {
    if (req.method !== 'GET' || req.url !== '/media-worker.js' || req.headers.authorization || req.headers.cookie) {
      res.writeHead(404).end()
      return
    }
    res.writeHead(200, { ...headers, 'Content-Type': 'text/javascript' }).end(readFileSync(join(site, 'media-worker.js')))
  }).listen(0, '127.0.0.1')
  await once(worker, 'listening')
  origin = 'https://localhost:' + worker.address().port
  return '--ignore-certificate-errors-spki-list=' + createHash('sha256').update(spki).digest('base64')
}

async function startBrowser() {
  // The live run uses the real worker, origin and normal certificate checks.
  const routing = []
  if (live) {
    origin = 'https://bluefin.mov'
    if (env.BLUEFIN_EDGE_IP) routing.push('--host-resolver-rules=MAP bluefin.mov ' + env.BLUEFIN_EDGE_IP)
  } else {
    routing.push(await serveLocalWorker())
  }
  browser = await chromium.launch({ args: [
    '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader', '--enable-webgl',
    '--ignore-gpu-blocklist', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--disable-vulkan-surface',
    ...routing,
    '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'
  ] })
}

async function unlock(page) {
  await page.locator('#unlock').click()
  await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
  if (await page.locator('#gate').count()) await page.locator('#unlock').click()
  await page.locator('canvas').first().waitFor({ state:'attached', timeout: 30000 })
  await page.waitForFunction(() => !!navigator.serviceWorker.controller)
  const assets = '/assets/' + readdirSync(join(site, 'assets'))[0]
  if (live) {
    assert.equal(await page.evaluate(() => new URL(document.scripts[0].src).pathname.split('/')[2]),
      assets.split('/')[2], 'Deployed build changed during the test')
  }
  const universal = readdirSync(join(site, assets, 'snippets')).find(dir => dir.startsWith('bluefin-universal-'))
  await page.evaluate(async ([assets, universal]) => {
    window.client = await import(assets + '/bluefin_gpui.js')
    window.platform = await import(assets + '/snippets/' + universal + '/mesh-platform.js')
    window.sources = async () => JSON.parse(await client.webLinkedLibraries()).libraries
  }, [assets, universal])
}

async function receive(name, code, count, issuer) {
  stage = name + ' profile unlock'
  const context = await browser.newContext({
    viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, colorScheme: 'dark'
  })
  await context.route('**/*', route => {
    const req = route.request(), url = new URL(req.url())
    if (allowed.includes(url.origin + '/')) return route.continue()
    if (url.origin !== origin || req.method() !== 'GET' || url.search || req.headers().authorization ||
        req.headers().cookie || req.postData()) return route.abort()
    const path = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (!existsSync(join(site, path))) return route.abort()
    if (live) return route.continue()
    return route.fulfill({ path: join(site, path), headers, contentType: mime[extname(path)] || 'application/octet-stream' })
  })
  const page = await context.newPage()
  const cdp = await context.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true,
    hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true, hasHmacSecret: true
  } })
  let relayed = false
  page.on('websocket', ws => {
    const url = new URL(ws.url())
    if (url.protocol === 'wss:' && allowed.includes('https://' + url.host + '/')) relayed = true
    else failures.push(name + ' unexpected websocket')
  })
  page.on('pageerror', () => failures.push(name + ' uncaught browser error'))
  await page.goto(origin + (issuer && useShortCode ? '/' : '/#bluefin-connect=' + code))
  assert(page.url() === origin + '/', 'Launch fragment was not removed')
  await unlock(page)
  stage = name + ' approval'
  if (issuer && useShortCode) {
    await wait(1400)
    await page.touchscreen.tap(307, 29)
    const field = page.locator('#pair-entry')
    await field.tap({timeout:10000})
    await page.keyboard.type(code, {delay:40})
    await page.locator('#pair-submit').tap()
    await Promise.all([issuer, page].map(p => p.locator('#pair-yes').waitFor({timeout:30000})))
    const [first, second] = await Promise.all([issuer, page].map(p => p.locator('#pair-digits').innerText()))
    assert(first.length === 9 && first === second, 'Comparison mismatch')
    await page.locator('#pair-yes').tap()
    await issuer.locator('#pair-yes').tap()
    console.log(name, 'entered the short code and both screens confirmed the same comparison')
  } else {
    if (!issuer && env.BLUEFIN_TEST_INTERRUPT === '1') {
      stage = 'Network interrupted after durable enrollment'
      await context.setOffline(true)
      await page.locator('#pair-accept').tap({timeout:12000})
      await until(() => page.evaluate(async () => {
        const record = JSON.parse(await platform.loadMeshVault())
        return JSON.parse(record.value)?.state.phase === 'enrolling' &&
          bluefinPreferences.getItem('bluefin.gpui.rememberLinks') === 'true'
      }))
      await page.goto('about:blank')
      await context.setOffline(false)
      await page.goto(origin + '/')
      await unlock(page)
      console.log('Reloaded an interrupted enrollment with no invitation in the URL')
    } else await page.locator('#pair-accept').tap({timeout:12000})
  }
  if (name === 'B' && env.BLUEFIN_TEST_SCOPE === '1') {
    stage = 'Device only, then explicit sharing'
    const list = issuer.locator('#pair-devices')
    const share = list.getByRole('button',{name:'Share Original library'})
    await share.waitFor({timeout:60000})
    assert.equal(await page.evaluate(async () => (await sources()).length), 0)
    checkGrants(1)
    await share.tap()
    await list.getByRole('button',{name:'Confirm sharing'}).tap()
    console.log('Device-only pairing created no grants. Confirmed library sharing for that peer.')
  }
  await until(() => page.evaluate(async first => {
    if (bluefinPreferences.getItem('bluefin.gpui.rememberLinks') !== 'true' || (await sources()).length !== 1) return false
    const journal = JSON.parse(await platform.loadMeshLibraryLinks())
    if (first) return journal.value === null
    return JSON.parse(journal.value)?.receivers.some(r => r.adopted && r.state === 'approved')
  }, count === 1), 120000)
  assert(relayed, 'Browser did not establish an approved relay connection')
  checkGrants(count)
  // Allow the automatic GPUI source selection to settle before a second open.
  await wait(4000)
  await verifyMedia(page, name)
  return page
}

async function issue(page, name) {
  stage = name + ' QR issuance'
  if (!useShortCode || name !== 'A') await page.touchscreen.tap(307, 29) // Connect in the phone toolbar
  await page.locator('#pair-show').waitFor({timeout:10000})
  await page.setViewportSize({ width: 1366, height: 850 })
  if (name === 'A' && env.BLUEFIN_TEST_SCOPE === '1') {
    await page.locator('#pair-scope').selectOption('device')
    await page.waitForFunction(() => document.querySelector('#pair-scope').value === 'device')
  }
  await page.locator('#pair-show').tap()
  await page.locator('#pair-qr[src]').waitFor({timeout:6000})
  if (useShortCode) {
    const short = await page.locator('#pair-code').inputValue()
    assert(/^[A-Z0-9]{4}-[A-Z0-9]{4}$/.test(short), 'Missing short code')
    return short
  }
  let code
  await until(async () => {
    const image = new Uint8Array(await page.screenshot())
    const results = await reader.readBarcodes(image, { tryHarder: true })
    const prefix = origin + '/#bluefin-connect='
    code = results.find(r => r.text.startsWith(prefix))?.text.slice(prefix.length)
    return !!code
  })
  console.log(name, 'decoded the displayed invitation')
  return code
}

async function verifyMedia(page, name, play = false) {
  stage = name + ' account, catalog and media'
  // Keep handles and descriptors inside the page. Drive the real worker's
  // WindowClient-bound media grant with the same range as mesh_restore_process.
  const result = await page.evaluate(async play => {
    const [source] = await sources()
    const session = JSON.parse(await client.webLinkedLibraryOpen(source.id))
    const get = async (path, query = []) =>
      JSON.parse(await client.webMeshRequest(session.handle, 'GET', path, JSON.stringify(query)))
    const me = await get('Users/Me')
    const items = await get('Items', [['Recursive', 'true'], ['IncludeItemTypes', 'Movie'], ['Limit', '20']])
    const movie = items.Items.find(item => item.Name === 'Bluefin Relay Fixture')
    if (!movie) throw Error('Missing fixture movie')
    const prefix = '/Videos/' + movie.Id + '/'
    const channel = new MessageChannel()
    const reply = new Promise(resolve => { channel.port1.onmessage = event => resolve(event.data) })
    navigator.serviceWorker.controller.postMessage({
      op: 'start', authorization: '', meshHandle: session.handle, base: session.origin,
      plan: { prefix, url: new URL(prefix + 'stream?Static=true', session.origin).href }
    }, [channel.port2])
    const grant = await Promise.race([reply, new Promise(resolve => setTimeout(resolve, 10000))])
    channel.port1.close()
    if (!grant?.ok) throw Error('Media worker grant failed')
    const response = await fetch(grant.route, { headers: { Range: 'bytes=0-63' }, signal: AbortSignal.timeout(45000) })
    const bytes = [...new Uint8Array(await response.arrayBuffer())]
    if (play) {
      // Decode the same grant in the recipient's window. A successful range
      // read alone cannot prove that a browser can play the recording.
      const video = document.createElement('video')
      video.muted = true
      video.playsInline = true
      document.body.append(video)
      let timer
      try {
        await new Promise((resolve, reject) => {
          timer = setTimeout(() => reject(Error('No advancing video frames')), 45000)
          video.onerror = () => reject(Error('Media error ' + video.error?.code))
          let first
          const frame = (_, info) => {
            first ??= info.mediaTime
            if (info.width > 0 && info.height > 0 && info.mediaTime >= first + 1) resolve()
            else video.requestVideoFrameCallback(frame)
          }
          video.requestVideoFrameCallback(frame)
          video.src = grant.route
          video.play().catch(() => reject(Error('Playback refused')))
        })
      } finally {
        clearTimeout(timer)
        video.pause()
        video.removeAttribute('src')
        video.load()
        video.remove()
      }
    }
    window.revoke = async () => {
      await client.webMeshLogout(session.handle)
      try { await get('Users/Me') } catch { return (await sources()).length === 0 }
      return false
    }
    return { name: me.Name, status: response.status, bytes }
  }, play)
  assert.deepEqual(result, { name: user, status: 206, bytes: expected })
  console.log(name, 'verified account, fixture movie and 64 exact media bytes')
  if (play) console.log(name, 'decoded more than a second of video without either issuing browser')
}

async function recover(page) {
  stage = 'Save protected account file'
  const marker = 'recovery-check-' + crypto.randomUUID()
  await page.evaluate(value => bluefinPreferences.setItem('bluefin.gpui.recoveryCheck',value), marker)
  await page.touchscreen.tap(307,29)
  await page.locator('#pair-recovery summary').tap({timeout:10000})
  const [download] = await Promise.all([
    page.waitForEvent('download', {timeout:10000}),
    page.locator('#pair-backup').tap()
  ])
  const buffer = readFileSync(await download.path())
  await download.delete()
  console.log('Saved recovery file outside browser storage')
  assert(!buffer.includes(marker) && !buffer.includes('peer_routes') && !buffer.includes('bluefin.gpui.'))
  const oldSpace = await page.evaluate(() => bluefinConnectStorage.namespace)
  stage = 'Erase all browser site data'
  const cdp = await page.context().newCDPSession(page)
  await page.goto('about:blank')
  await cdp.send('Storage.clearDataForOrigin',{origin,storageTypes:'all'})
  await page.goto(origin + '/')
  await page.locator('#restore').waitFor()
  const choose = async data => {
    await page.locator('#backup-file').setInputFiles({name:'test.bluefin', mimeType:'application/octet-stream', buffer:data})
    await page.waitForFunction(() => document.querySelector('#unlock').textContent.includes('Restore with passkey'))
  }
  stage = 'Reject a modified backup'
  const bad = JSON.parse(buffer.toString())
  bad.ciphertext = (bad.ciphertext.startsWith('A') ? 'B' : 'A') + bad.ciphertext.slice(1)
  await choose(Buffer.from(JSON.stringify(bad)))
  await page.locator('#unlock').click()
  await page.waitForFunction(() => document.querySelector('#notice').textContent.includes('backup'))
  assert(await page.evaluate(() => !localStorage.getItem('bluefin.browser.v1') && !globalThis.bluefinConnectStorage))
  await page.locator('#existing').click()
  console.log('Modified recovery file rejected before publishing any profile')
  stage = 'Recover with the original passkey'
  await choose(buffer)
  await unlock(page)
  assert(await page.evaluate(([marker, oldSpace]) =>
    bluefinPreferences.getItem('bluefin.gpui.recoveryCheck') === marker &&
    bluefinConnectStorage.namespace !== oldSpace &&
    bluefinPreferences.getItem('bluefin.gpui.rememberLinks') === 'true', [marker, oldSpace]))
  console.log('Restored encrypted preferences to a fresh namespace')
  stage = 'Restore saved grants in the new namespace'
  await until(() => page.evaluate(async () => platform.meshRemembered() && (await sources()).length === 1))
  await verifyMedia(page, 'Recovered profile', true)
  console.log('Cleared all site data, rejected tampering and recovered progress and library playback with the original passkey')
}

async function restore(page, name, count, play = false) {
  stage = name + ' reload'
  await page.reload({ waitUntil: 'domcontentloaded' })
  await unlock(page)
  const early = useShortCode && name.startsWith('A ')
  await wait(early ? 1200 : 2500)
  if (early) {
    await page.touchscreen.tap(307, 29)
    await page.locator('#pair-show').waitFor({timeout:5500})
    console.log('A opened Connect while its saved library was restoring')
  }
  await until(() => page.evaluate(async n => platform.meshRemembered() && (await sources()).length === n, count))
  if (count) await verifyMedia(page, name, play)
}

const root = mkdtempSync(join(tmpdir(), 'bluefin-handoff-'))
try {
  const first = await startFixture()
  stage = 'Chromium startup'
  await startBrowser()
  const timer = setTimeout(() => browser.close(), 420000)
  timer.unref()
  const a = await receive('A', first, 1)
  await restore(a, 'A after reload', 1)
  const b = await receive('B', await issue(a, 'A'), 2, a)
  if (env.BLUEFIN_TEST_WITHDRAW === '1') {
    stage = 'Withdraw B from A after reload'
    await b.context().close()
    await a.setViewportSize({width:390,height:844})
    await restore(a, 'A with a linked device', 1)
    if (!useShortCode) await a.touchscreen.tap(307,29)
    const list = a.locator('#pair-devices')
    const stop = list.getByRole('button',{name:'Stop sharing'})
    await stop.waitFor({timeout:15000})
    await stop.tap()
    await list.getByRole('button',{name:'Confirm withdrawal'}).tap()
    await until(() => db.prepare('SELECT count(*) n FROM BluefinMeshSessions WHERE Revoked=1').get().n === 1,60000)
    await until(async () => (await list.innerText()).includes('You share · No libraries'))
    checkGrants(2,1)
    await restore(a, 'A after withdrawal', 1)
    const count = await a.evaluate(async () => JSON.parse(await client.webDeviceLinks('{"operation":"status"}',true)).peers.length)
    assert.equal(count,1)
    assert.deepEqual(failures, [])
    clearTimeout(timer)
    console.log('Withdrew only B’s library grant while B was closed. A retained media access and the device link.')
  } else {
    const introduce = env.BLUEFIN_TEST_ALL_ONLINE === "1"
    if (!introduce) await a.context().close()
    const c = await receive('C', await issue(b, 'B'), 3, b)
    if (introduce) {
      stage = 'A and C authenticate one another through B'
      await until(async () => {
        const seen = await Promise.all([a,c].map(page => page.evaluate(async () =>
          JSON.parse(await client.webLinkedLibraries()).reachable)))
        return seen.every(n => n === 1)
      }, 60000)
      console.log('Both participants independently verified the introduced peer')
      checkGrants(3)
      await a.context().close()
    }
    await b.context().close()
    if (env.BLUEFIN_TEST_RECOVERY === '1') {
      await restore(c, 'C before export', 1)
      await recover(c)
    }
    await restore(c, 'C alone after reload', 1, true)
    checkGrants(3)
    stage = 'C sign-out'
    assert(await c.evaluate(() => window.revoke()), 'Retired session still accessible')
    checkGrants(3, 1)
    await restore(c, 'C after sign-out', 0)
    checkGrants(3, 1)
    clearTimeout(timer)
    assert.deepEqual(failures, [])
    console.log('Three device keys, one account, two consumed approvals. C stayed signed out after reload.')
  }
} catch (error) {
  // Only aggregate counters. No identifiers, source names, keys or invitation data.
  for (const context of browser?.contexts() ?? []) {
    for (const page of context.pages()) {
      const counts = await page.evaluate(async () => {
        const body = JSON.parse(await platform.loadMeshLibraryLinks())
        const journal = JSON.parse(body.value ?? '{}')
        const {reachable, libraries} = JSON.parse(await client.webLinkedLibraries())
        const names = (await indexedDB.databases()).map(d => d.name)
        return {reachable, libraries: libraries.length, revision: body.revision,
          scoped:names.includes('bluefin-mesh-v1-'+bluefinConnectStorage.namespace),
          legacy:names.includes('bluefin-mesh-v1'), persistent:platform.meshRemembered(),
          receivers:journal.receivers?.length, approved:journal.receivers?.filter(r=>r.adopted).length,
          offers:journal.authorities?.length, approvals:journal.approvals?.length}
      }).catch(()=>null)
      if (counts) console.error('Link status', JSON.stringify(counts))
    }
  }
  // Never put launch fragments, credentials or request headers in a test log.
  const reason = String(error.message).split('\n')[0].replace(/https?:\/\/\S+|[A-Za-z0-9_-]{25,}/g, '[redacted]')
  console.error('Failed during ' + stage, reason, failures)
  process.exitCode = 1
} finally {
  await browser?.close().catch(() => { process.exitCode = 1 })
  worker?.close()
  db?.close()
  if (server?.pid && server.exitCode === null && !server.signalCode) {
    const done = once(server, 'exit')
    const kill = setTimeout(() => server.kill('SIGKILL'), 15000)
    if (token) await admin('POST', '/System/Shutdown', undefined, 204).catch(() => server.kill())
    else server.kill()
    const [code] = await done
    clearTimeout(kill)
    if (code !== 0) process.exitCode = 1
  }
  rmSync(root, { recursive: true, force: true })
}
