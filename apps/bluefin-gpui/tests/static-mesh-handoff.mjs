// Opt-in real relay integration for the --static-site build. Run with Node 24+,
// Playwright Chromium, zxing-wasm 2, OpenSSL, and the same candidate environment
// as ferrofin-api/tests/mesh_restore_process.rs. Set BLUEFIN_TEST_SERVER_BINARY,
// BLUEFIN_TEST_SERVER_SHA256 and BLUEFIN_TEST_RELAY_URL. BLUEFIN_TEST_FFMPEG
// and BLUEFIN_TEST_FFPROBE may point to local test tools.
// node tests/static-mesh-handoff.mjs <static-site build directory>
// BLUEFIN_TEST_LIBRARY_PLAYBACK=1 tests the real Home Play action after
// reconnect. A successful range read alone doesn't exercise PlaybackInfo.
// BLUEFIN_TEST_LAN=1 requires a private IPv4 interface. Verify the direct
// channel carries a full range, then drop it and reuse the same media grant.
// Add BLUEFIN_TEST_ROOM_END=1 to exercise decoder retirement and Replay in the Den.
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
import { createServer as tcpServer, createConnection } from 'node:net'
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
const requireLan = env.BLUEFIN_TEST_LAN === '1'
const roomEnd = env.BLUEFIN_TEST_ROOM_END === '1'
const automaticStorage = env.BLUEFIN_TEST_AUTOMATIC_STORAGE === '1'
const friends = env.BLUEFIN_TEST_FRIENDS === '1'
const bridge = automaticStorage || env.BLUEFIN_TEST_AUTO_NETWORK === '1'
// With BLUEFIN_TEST_AUTO_NETWORK=1, exercise the passkey owner's actual
// introduced grant, including a container that requires a browser transcode.
const ownerPlayback = bridge && env.BLUEFIN_TEST_OWNER_PLAYBACK === '1'
const earlyReload = bridge && env.BLUEFIN_TEST_EARLY_RELOAD === '1'
const live = env.BLUEFIN_LIVE_RELEASE === '1'
// The fixture owner always supplies the first full enrollment invitation.
// For both later links, optionally exercise the in-page short-code flow.
// A scoped viewer invitation still needs the trusted host review.
const viewerInvite = env.BLUEFIN_TEST_VIEWER_INVITATION === '1'
if (viewerInvite) assert(!bridge && !live)
const useShortCode = env.BLUEFIN_TEST_SHORT_WEB === '1'
let site = resolve(process.argv[2])
const upgrade = env.BLUEFIN_TEST_FRIEND_UPGRADE
if (upgrade) assert(friends && useShortCode && !bridge && !live,
  'Use a local legacy build and enable the three-browser short-code test')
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

async function owner(action) {
  const sock = createConnection(join(root, 'identity/control.sock'))
  const chunks = []
  sock.on('data', data => chunks.push(data))
  sock.end(JSON.stringify(action))
  await once(sock,'end')
  const view = JSON.parse(Buffer.concat(chunks).toString())
  assert(!view.error, 'Library owner command failed')
  return view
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
    relay_urls: [relay], compatibility_only: true, allow_experimental_pqc: true
  }))
  tcp.close()
  udp.close()
  async function start(selected) {
  server = spawn(candidate, [], { cwd: root, stdio: ['ignore', 'pipe', 'ignore'], env: {
    BLUEFIN_LOCAL_CONNECT_SOCKET:join(root, 'identity/control.sock'),
    ...(selected ? { BLUEFIN_LOCAL_CONNECT_MEDIA_ACCOUNT:selected } : {}),
    ...(ownerPlayback ? {BLUEFIN_OWNER_PLAYBACK:'1'} : {}),
    ...(env.BLUEFIN_TEST_STORAGE || automaticStorage || ownerPlayback || friends ? {BLUEFIN_MANAGED_STORAGE:join(root,'data')} : {}),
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
  }
  await start()
  if (bridge) {
    const viewer = await admin('POST','/Users/New',{Name:'Library viewer', Password:crypto.randomUUID()})
    assert(viewer.Id && !viewer.Policy.IsAdministrator)
    await admin('POST','/Users/'+viewer.Id+'/Policy',{...viewer.Policy,EnableRemoteAccess:true, EnableAllFolders:true, EnableMediaPlayback:true},204)
    server.kill('SIGTERM')
    await once(server,'exit')
    await start(viewer.Id)
    await until(() => existsSync(join(root, 'identity/control.sock')))
    assert.equal((await owner({action:'status'})).autoShareLibrary,false)
  }
  db = new DatabaseSync(join(root, 'data/ferrofin.db'), { readOnly: true, timeout: 2000 })
  stage = 'fixture library scan'
  if (ownerPlayback) {
    execFileSync(env.BLUEFIN_TEST_FFMPEG, ['-loglevel','error','-nostdin','-i',fixture.pathname,
      '-c','copy',join(root,'movies/Bluefin Relay Fixture.mkv')])
  } else copyFileSync(fixture, join(root, 'movies/Bluefin Relay Fixture.mp4'))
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
  if (bridge) return (await admin('POST','/Bluefin/Connect/Devices',{action:'issue',lifetimeSeconds:300})).code
  await until(() => existsSync(join(root, 'identity/control.sock')))
  // A disposable native reviewer verifies exactly one outstanding prompt
  // for this request. Never use a real operator socket or browser credential.
  const path = '/Bluefin/Accounts/Mesh/Invite'
  const body = { intent: 'device_connect', includeImages: false, lifetimeSeconds: 300 }
  const prompt = await admin('POST', path, body, 428)
  assert.equal(prompt.code, 'native_approval_required')
  assert.equal(prompt.action, 'Issue an invitation')
  const inbox = await owner({action:'pendingApprovals'})
  assert.equal(inbox.length, 1)
  const [entry] = inbox
  assert(entry.id === prompt.id && entry.action === prompt.action && entry.approved === false)
  const digest = createHash('sha256')
  for (const part of ['POST', path, '', JSON.stringify(body)]) {
    const length = Buffer.alloc(8)
    length.writeBigUInt64BE(BigInt(Buffer.byteLength(part)))
    digest.update(length).update(part)
  }
  assert(entry.requestDigest === digest.digest('hex'), 'Invitation review did not match')
  assert((await owner({action:'approveRequest',id:prompt.id})).approved === true)
  const invite = await admin('POST', path, body)
  assert.deepEqual(await owner({action:'pendingApprovals'}), [])
  assert(invite.code && invite.singleUse && invite.intent === 'device_connect')
  return invite.code
}

function checkGrants(count, revoked = 0) {
  const row = db.prepare("SELECT count(*) sessions, count(distinct UserId) accounts, " +
    "count(distinct DevicePublicKey) keys, sum(Revoked) revoked, " +
    "(SELECT count(*) FROM BluefinDeviceAccess WHERE State='consumed') consumed, " +
    "(SELECT count(*) FROM BluefinDeviceAccess WHERE State IN ('pending','approved')) pending " +
    "FROM BluefinMeshSessions").get()
  assert.deepEqual({ ...row }, { sessions: count, accounts: 1, keys: count, revoked, consumed: bridge ? count : count - 1, pending: 0 })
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
    '--enable-unsafe-swiftshader', '--use-gl=angle', roomEnd ? '--use-angle=vulkan' : '--use-angle=swiftshader', '--enable-webgl',
    '--ignore-gpu-blocklist', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--disable-vulkan-surface',
    ...routing,
    '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'
  ] })
}

async function unlock(page, existing = false) {
  await page.locator(existing ? '#existing' : '#unlock').click()
  await page.waitForFunction(() => !!document.querySelector('canvas') ||
    !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
  if (await page.locator('#gate #unlock:enabled').count()) await page.locator('#unlock').click()
  await page.locator('canvas').first().waitFor({ state:'attached', timeout: 30000 })
  await loadClient(page)
}

async function loadClient(page) {
  await page.waitForFunction(() => !!navigator.serviceWorker.controller)
  const assets = '/assets/' + readdirSync(join(site, 'assets'))[0]
  if (live) {
    assert.equal(await page.evaluate(() => new URL([...document.scripts].find(s=>s.src.endsWith("/boot.js")).src).pathname.split('/')[2]),
      assets.split('/')[2], 'Deployed build changed during the test')
  }
  const universal = readdirSync(join(site, assets, 'snippets')).find(dir => dir.startsWith('bluefin-universal-'))
  await page.evaluate(async ([assets, universal]) => {
    window.client = await import(assets + '/bluefin_gpui.js')
    window.platform = await import(assets + '/snippets/' + universal + '/mesh-platform.js')
    window.sources = async () => JSON.parse(await client.webLinkedLibraries()).libraries
  }, [assets, universal])
}

let firstBrowser
const authorizedPeers = new Map()
async function resumeMatchedBrowsers(issuer, recipient) {
  stage = 'Save a matched device and a pending recipient on the earlier release'
  const pair = [issuer, recipient]
  const records = () => Promise.all(pair.map(page => page.evaluate(async () => {
    const state = JSON.parse(await client.webDeviceLinks('{"operation":"status"}',true))
    return {peer:state.peers.length === 1 && state.peers[0].id, pending:!!state.pending,
      issuing:!!state.issuing, profile:bluefinConnectStorage.namespace}
  })))
  let before
  await until(async () => {
    before = await records()
    // The old library offer can hold the recipient at Confirming even
    // though the issuer has already persisted that recipient's identity.
    return before[0].peer && before[0].issuing && before[1].pending
  },75000)
  assert(before.every(r => r.profile))
  await Promise.all(pair.map(p => p.goto('about:blank')))
  site = resolve(upgrade)
  stage = 'Resume existing browsers with the original passkeys and no new invitation'
  await Promise.all(pair.map(async page => {
    await page.goto(origin + '/')
    await unlock(page)
    await page.locator('#gate').waitFor({state:'detached',timeout:90000})
  }))
  await until(async () => (await records()).every((r,i) =>
    r.peer && (!before[i].peer || r.peer === before[i].peer) &&
    r.profile === before[i].profile && !r.pending && !r.issuing),75000)
  await until(() => issuer.evaluate(async () => (await sources()).length === 1))
  if (!await issuer.locator('#connect-dialog').isVisible()) await issuer.touchscreen.tap(307,29)
  console.log('Both original profiles resumed the matched link without another code.')
}

async function receive(name, code, count, issuer) {
  stage = name + ' profile unlock'
  const context = await browser.newContext({
    viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, colorScheme: 'dark'
  })
  if (requireLan) await context.addInitScript(() => {
    const create = RTCPeerConnection.prototype.createDataChannel
    window.lanBytes = 0
    RTCPeerConnection.prototype.createDataChannel = function (...args) {
      const channel = create.apply(this, args)
      if (channel.label === 'bluefin-iroh-v1') {
        channel.addEventListener('open', () => { window.lanChannel = channel })
        channel.addEventListener('message', event => { window.lanBytes += event.data.byteLength })
      }
      return channel
    }
  })
  await context.route('**/*', route => {
    const req = route.request(), url = new URL(req.url())
    if (url.protocol === 'https:' && url.pathname === '/ping' && allowed.includes(url.origin + './')) return route.continue()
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
    if (url.protocol === 'wss:' && url.pathname === '/relay' && allowed.includes('https://' + url.host + './')) relayed = true
    else failures.push(name + ' unexpected websocket')
  })
  page.on('pageerror', () => failures.push(name + ' uncaught browser error'))
  if (name === 'A') firstBrowser = page
  // Direct bridge invitations also use the device service, even without a browser issuer.
  const accountInvite = !issuer && !bridge
  const pasteLibrary = !issuer && env.BLUEFIN_TEST_PASTE_LIBRARY === '1'
  await page.goto(origin + (pasteLibrary || (issuer && useShortCode) ? '/' : '/#bluefin-connect=' + code))
  assert(page.url() === origin + '/', 'Launch fragment was not removed')
  await unlock(page)
  stage = name + ' approval'
  if (pasteLibrary) {
    // Simulate the authorized text read in an isolated browser, without
    // writing a private invitation to the machine's system clipboard.
    await wait(1400)
    await page.touchscreen.tap(307,29)
    const field = page.locator('#pair-entry')
    await field.tap({timeout:10000})
    await page.evaluate(text => Object.defineProperty(navigator,'clipboard',{
      value:{readText: async () => text}, configurable:true
    }), origin+'/#bluefin-connect='+code)
    await page.locator('#pair-paste').tap()
    if (accountInvite && !upgrade) {
      const enroll = page.getByRole('button',{name:'Enroll this browser',exact:true})
      await enroll.waitFor()
      assert.equal(await field.inputValue(),'')
      await enroll.tap()
    } else await page.locator('#pair-submit').tap()
    console.log('Submitted the pasted invitation after explicit confirmation')
  } else if (issuer && useShortCode) {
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
      assert(accountInvite, 'Interrupt requires a library account invitation')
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
    } else if (accountInvite) await page.locator('#pair-accept').tap({timeout:12000})
    else {
      assert(await page.evaluate(()=>window.bluefinJoinOnUnlock === true))
      assert(await page.locator('#pair-accept').isHidden())
    }
  }
  if (bridge) {
    // A paired browser may help route traffic, but it cannot re-share its grant.
    if (issuer) {
      stage = name + ' confirms a peer link with no library'
      await until(() => page.evaluate(async () =>
        JSON.parse(await client.webDeviceLinks('{"operation":"status"}',true)).peers.length === 1))
      assert.equal(await page.evaluate(async () => (await sources()).length),0)
      checkGrants(count-1)
      if (earlyReload) await issuer.context().close()
      const next = await admin('POST','/Bluefin/Connect/Devices',{action:'issue',lifetimeSeconds:300})
      await page.goto('about:blank')
      await page.goto(origin+'/#bluefin-connect='+next.code)
      await unlock(page)
      assert(await page.evaluate(()=>window.bluefinJoinOnUnlock === true))
    }
    stage = name + ' requests independent owner authorization'
    await until(async () => (await owner({action:'status'})).peers.length === count)
    const view = await owner({action:'status'})
    const candidates = view.peers.filter(p => !authorizedPeers.has(p.endpoint_id.join('.')))
    assert.equal(candidates.length,1)
    const endpoint = candidates[0].endpoint_id
    assert.equal(await page.evaluate(async () => (await sources()).length),0)
    assert.equal(db.prepare('SELECT count(*) n FROM BluefinMeshSessions').get().n,count-1)
    if (earlyReload) {
      await until(() => page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.rememberLinks') === 'true'))
      await restore(page,name+' before library access',0)
    }
    await assert.rejects(owner({action:'autoShareLibrary',enabled:true}),/Library owner command failed/)
    assert.equal((await owner({action:'grantLibrary',endpoint})).autoShareLibrary,false)
    authorizedPeers.set(endpoint.join('.'),endpoint)
  } else if (issuer) {
    if (upgrade && name === 'B') await resumeMatchedBrowsers(issuer,page)
    const friend = friends && name === 'B'
    if (!viewerInvite || friend) {
      stage = name + ' device only, then explicit sharing'
      const list = issuer.locator('#pair-devices')
      const introduced = friends && name === 'C'
      const target = introduced ? list.locator('article').filter({hasText:'Just linked'}) : list
      const share = target.getByRole('button',{name:introduced ? /^Share / : 'Share Original library'})
      await share.waitFor({timeout:60000})
      assert.equal(await page.evaluate(async () => (await sources()).length), 0)
      if (upgrade && name === 'B') {
        // An old automatic offer may have registered a pending request.
        // It must never become a library session without explicit review.
        assert.equal(db.prepare('SELECT count(*) n FROM BluefinMeshSessions').get().n,1)
        const rows = db.prepare('SELECT State FROM BluefinDeviceAccess').all()
        assert(rows.length <= 1 && rows.every(row => row.State === 'pending'))
      } else checkGrants(count-1)
      await share.tap()
      stage = name + ' library and permission selection'
      const mode = list.getByRole('combobox',{name:'Access'})
      await mode.waitFor({timeout:30000})
      assert.equal(await mode.locator('option[value=friend]').count(),introduced ? 0 : 1)
      if (introduced) assert.equal(await mode.locator('option').count(),1)
      await mode.selectOption(friend ? 'friend' : 'read')
      await list.getByRole('button',{name:'Confirm sharing'}).tap()
    } else {
      await until(async()=> (await owner({action:'pendingApprovals'})).length === 1,90000)
      assert.equal(await page.evaluate(async () => (await sources()).length),0)
      assert.equal(db.prepare('SELECT count(*) n FROM BluefinMeshSessions').get().n,count-1)
    }
    stage = name + ' trusted library review'
    await until(async () => {
      const pending = await owner({action:'pendingApprovals'})
      if (!pending.length) return false
      assert.equal(pending.length,1)
      const [{action,id,details}] = pending
      assert(action.startsWith('Share library'))
      assert.equal(details.friendAccess,friend)
      if (!(await issuer.locator('#pair-message').innerText()).includes(id)) return false
      assert((await owner({action:'approveRequest',id})).approved)
      return true
    },90000)
    stage = name + ' approved library handoff'
    console.log('Device link created no grants. Matched the host review and confirmed the selected permissions.')
  }
  await until(() => page.evaluate(async first => {
    if (bluefinPreferences.getItem('bluefin.gpui.rememberLinks') !== 'true' || (await sources()).length !== 1) return false
    const journal = JSON.parse(await platform.loadMeshLibraryLinks())
    if (first && !journal.value) return true
    return JSON.parse(journal.value)?.receivers.some(r => r.adopted && r.state === 'approved')
  }, count === 1), 120000)
  assert(relayed, 'Browser did not establish an approved relay connection')
  checkGrants(count)
  // Allow the automatic GPUI source selection to settle before a second open.
  await wait(4000)
  if (!ownerPlayback && env.BLUEFIN_TEST_LIBRARY_PLAYBACK !== '1') await verifyMedia(page, name)
  return page
}

async function issue(page, name) {
  stage = name + ' QR issuance'
  // A verified media read can finish before the launch surface has let
  // go of the phone toolbar. Never send the only tap into that overlay.
  if (!await page.locator('#connect-dialog').isVisible()) {
    await page.locator('#gate').waitFor({state:'detached',timeout:10000})
    await page.touchscreen.tap(307, 29)
  }
  if (await page.locator('#pair-another').isVisible()) await page.locator('#pair-another').tap()
  await page.locator('#pair-show').waitFor({timeout:10000})
  // Keep both screens at phone size through the comparison and library review.
  if (!useShortCode) await page.setViewportSize({ width: 1366, height: 850 })
  if (upgrade && name === 'A') {
    await page.locator('#pair-scope').selectOption('libraries')
  } else {
    assert.equal(await page.locator('#pair-scope').inputValue(),'device')
    assert.equal(await page.locator('#pair-auto').count(),0)
  }
  if (friends) { await page.locator('#pair-duration summary').tap(); await page.locator('#pair-expiry').selectOption('86400') }
  if (viewerInvite && (!friends || name === 'B')) {
    await page.getByRole('button',{name:'Share library',exact:true}).tap({timeout:20000})
    const folder = page.locator('#pair-folder')
    await folder.waitFor()
    if (await folder.locator('option').count() === 2) assert.equal(await folder.inputValue(),'0')
    else await folder.selectOption('0')
    assert.equal(await page.locator('#pair-show').innerText(),'Create library link')
  }
  await page.locator('#pair-show').tap()
  await page.locator('#pair-qr[src]').waitFor({state:'attached', timeout:6000})
  if (useShortCode) {
    const short = await page.locator('#pair-code').inputValue()
    assert(/^[0-9]{3}$/.test(short), 'Missing short code')
    return short
  }
  if (viewerInvite && (!friends || name === 'B')) {
    // Test the actual share-sheet payload locally. Never publish or log the link.
    await page.evaluate(() => Object.defineProperty(navigator,'share',{
      configurable:true, value:async data=>{ window.testInvitation = data }
    }))
    await page.locator('#pair-system').tap()
    const shared = await page.evaluate(() => {
      const {url,title} = window.testInvitation
      delete window.testInvitation
      delete navigator.share
      if (title !== 'Bluefin Connect' || url !== document.querySelector('#pair-link').value) return null
      const link = new URL(url)
      return link.origin === 'https://bluefin.mov' && link.pathname === '/' && !link.search &&
        link.hash.startsWith('#bluefin-connect=') ? link.hash.slice('#bluefin-connect='.length) : null
    })
    assert(shared, 'Expected one private link from the share sheet')
    console.log(name,'verified the one-use share-sheet URL')
    return shared
  }
  if (!await page.locator('#pair-advanced').evaluate(el=>el.open)) await page.locator('#pair-advanced summary').tap()
  await page.locator('#pair-qr').evaluate(img=>img.scrollIntoView({block:'center'}))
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

async function playFromHome(viewer) {
  // In this 390 x 844 fixture the only library title is the Home hero.
  await viewer.touchscreen.tap(95, 340)
  await viewer.waitForFunction(() => {
    const video = document.querySelector('#media')
    return video && video.videoWidth && !video.paused && video.readyState >= 2
  }, null, {timeout:20000})
  const start = await viewer.evaluate(() => document.querySelector('#media').currentTime)
  await viewer.waitForFunction(t => {
    const video = document.querySelector('#media')
    return video && !video.paused && video.currentTime > t + 4 && video.getVideoPlaybackQuality().totalVideoFrames > 1
  }, start, {timeout:12000})
}

// Wait for a matching, independent host decision. A click alone must never
// stand in for an acknowledged withdrawal, including on a delegated share.
async function withdrawFromOwner(a, recipients) {
  await a.setViewportSize({width:390,height:844})
  await restore(a, 'A with a linked device', 1)
  if (!useShortCode) await a.touchscreen.tap(307,29)
  const list = a.locator('#pair-devices')
  const stop = list.getByRole('button',{name:'Stop sharing'})
  await stop.waitFor({timeout:15000})
  await stop.tap()
  await list.getByRole('button',{name:'Confirm withdrawal'}).tap()
  stage = 'Check the separate host review for withdrawal'
  await until(async () => {
    const pending = await owner({action:'pendingApprovals'})
    if (!pending.length) return false
    assert.equal(pending.length,1)
    const [{action,id}] = pending
    assert(action.startsWith('Withdraw library access'))
    if (!(await a.locator('#pair-message').innerText()).includes(id)) return false
    assert.equal(db.prepare('SELECT count(*) n FROM BluefinMeshSessions WHERE Revoked=1').get().n,0)
    assert.equal((await owner({action:'approveRequest',id})).approved,true)
    console.log('Verified and confirmed the matching withdrawal on the original library host.')
    return true
  },90000)
  stage = 'Host applies the signed withdrawal'
  await until(() => db.prepare('SELECT count(*) n FROM BluefinMeshSessions WHERE Revoked=1').get().n === recipients,60000)
  await until(async () => (await list.innerText()).includes('You share · No libraries'))
  checkGrants(1+recipients,recipients)
  await restore(a, 'A after withdrawal', 1,true)
  const count = await a.evaluate(async () => JSON.parse(await client.webDeviceLinks('{"operation":"status"}',true)).peers.length)
  assert.equal(count,1)
}

async function verifyMedia(page, name, play = false, lan = false) {
  stage = name + ' account, catalog and media'
  // Keep handles and descriptors inside the page. Drive the real worker's
  // WindowClient-bound media grant with the same range as mesh_restore_process.
  const result = await page.evaluate(async ({play, pressure, lan, checkRole}) => {
    const [source] = await sources()
    const session = JSON.parse(await client.webLinkedLibraryOpen(source.id))
    const get = async (path, query = []) =>
      JSON.parse(await client.webMeshRequest(session.handle, 'GET', path, JSON.stringify(query)))
    const me = await get('Users/Me')
    const items = await get('Items', [['Recursive', 'true'], ['IncludeItemTypes', 'Movie'], ['Limit', '20']])
    const movie = items.Items.find(item => item.Name === 'Bluefin Relay Fixture')
    if (!movie) throw Error('Missing fixture movie')
    if (checkRole) {
      const friend = checkRole === 'B'
      if (me.BluefinFriendAccess !== friend) throw Error('Incorrect shared viewer role')
      // Ask for conversion even on a browser that can play the original.
      // The guest should receive a direct-play answer with no HLS plan.
      const body = {
        UserId:me.Id, IsPlayback:true, EnableDirectPlay:false, EnableDirectStream:false,
        EnableTranscoding:true, AutoOpenLiveStream:false, MaxStreamingBitrate:4000000,
        DeviceProfile:{
          Name:'Fixture browser', MaxStreamingBitrate:4000000,
          DirectPlayProfiles:[{Type:'Video',Container:'mp4',VideoCodec:'h264',AudioCodec:'aac'}],
          TranscodingProfiles:[{Type:'Video',Container:'ts',Protocol:'hls',Context:'Streaming',
            VideoCodec:'h264', AudioCodec:'aac', MinSegments:1, BreakOnNonKeyFrames:false}]
        }
      }
      const info = JSON.parse(await client.webMeshRequest(session.handle,'POST',
        'Items/'+movie.Id+'/PlaybackInfo','[]',JSON.stringify(body)))
      if (!info.MediaSources?.length || info.MediaSources.some(s=>!!s.TranscodingUrl) !== friend) {
        throw Error('Wrong playback conversion policy')
      }
    }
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
    const burst = pressure ? Promise.all(Array.from({length:12}, () => get('Users/Me'))) : []
    const response = await fetch(grant.route, { headers: { Range: 'bytes=0-63' }, signal: AbortSignal.timeout(45000) })
    const bytes = [...new Uint8Array(await response.arrayBuffer())]
    let direct
    if (lan) {
      const start = performance.now(), initial = window.lanBytes
      const range = async range => {
        const read = await fetch(grant.route, {
          headers: { Range: range }, cache: 'no-store', signal: AbortSignal.timeout(60000)
        })
        if (read.status !== 206) throw Error('Missing range response')
        return read.arrayBuffer()
      }
      const data = await range('bytes=0-1048575')
      const elapsed = Math.round(performance.now() - start)
      const received = window.lanBytes - initial
      const digest = [...new Uint8Array(await crypto.subtle.digest('SHA-256', data))]
      window.lanChannel.close()
      // Use an uncached range beyond the previous response.
      const afterClose = [...new Uint8Array(await range('bytes=1048576-1048639'))]
      direct = { digest, received, elapsed, afterClose }
    }
    if (pressure && !(await burst).every(item => item.Id === me.Id)) throw Error('Queued reads failed')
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
    return { name: me.Name, status: response.status, bytes, direct }
  }, {play,lan,checkRole:friends && ['B','C'].includes(name) ? name : null,
    pressure:play && env.BLUEFIN_TEST_BUSY_PLAYBACK === '1'})
  if (play && env.BLUEFIN_TEST_BUSY_PLAYBACK === '1') {
    assert.equal(await page.evaluate(() => performance.getEntriesByType('resource')
      .filter(entry => new URL(entry.name).pathname === '/mesh-policy.json').length), 0)
    console.log('Twelve overlapping account reads plus playback range succeeded. No relay policy requests.')
  }
  // Handoffs use a fresh personal viewer even though the library ID stays pinned.
  if (bridge || page !== firstBrowser) assert.match(result.name, /^Viewer-[0-9a-f]{32}$/)
  else assert.equal(result.name, user)
  assert.equal(result.status,206)
  assert.deepEqual(result.bytes,expected)
  if (lan) {
    const {digest, received, elapsed, afterClose} = result.direct
    const content = readFileSync(fixture)
    const size = 1024 * 1024
    assert.deepEqual(digest, [...createHash('sha256').update(content.subarray(0,size)).digest()])
    assert(received >= size, 'Expected the direct channel to carry the range')
    assert.deepEqual(afterClose, [...content.subarray(size,size+64)])
    console.log('1 MiB verified in', elapsed, 'ms with', received, 'direct bytes. Reused grant after closing channel.')
  }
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
    // A slow host can still have the launch surface over the toolbar.
    // Exercise early Connect when available without tapping through that surface.
    await page.waitForFunction(() => !document.querySelector('#gate') ||
      document.querySelector('#browse-now')?.getClientRects().length)
    if (await page.locator('#browse-now').isVisible()) {
      await page.locator('#browse-now').tap({timeout:2000}).catch(async error => {
        if (await page.locator('#gate').count()) throw error
      })
    }
    await page.locator('#gate').waitFor({state:'detached'})
    await page.touchscreen.tap(307, 29)
    await page.locator('#pair-show').waitFor({timeout:5500})
    console.log('A opened Connect after unlocking the saved profile')
  }
  await until(() => page.evaluate(async n => platform.meshRemembered() && (await sources()).length === n, count))
  if (count) await verifyMedia(page, name, play)
}

async function freshSession(page, expected) {
  stage = 'Fresh passkey profile, expected libraries ' + expected
  const cdp = await page.context().newCDPSession(page)
  await page.goto('about:blank')
  await cdp.send('Storage.clearDataForOrigin',{origin,storageTypes:'all'})
  await page.goto(origin + '/')
  await unlock(page,true)
  if (expected) {
    await until(() => page.evaluate(async () => (await sources()).length === 1),65000)
    await wait(3500)
    await verifyMedia(page,'Passkey recovery',true)
  } else {
    await wait(10000)
    assert.equal(await page.evaluate(async () => (await sources()).length),0)
  }
  assert.equal(await page.evaluate(async () => JSON.parse(await client.webDeviceLinks('{"operation":"status"}',true)).peers.length),0)
}

async function pinSecondOwner() {
  stage = 'Managed storage with explicit OS pin for the second grant only'
  const binding = () => db.prepare("SELECT lower(hex(v.Verifier)) verifier, s.UserId account FROM BluefinPasskeyLibraries v JOIN BluefinMeshSessions s ON v.SessionId=s.Id JOIN BluefinDeviceAccess a ON a.SessionId=s.Id JOIN BluefinDeviceLinkState d ON d.Id=1 JOIN json_each(d.Peers,'$.library_handoffs') h ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id)) WHERE json_extract(h.value,'$.introducedBy') IS NULL ORDER BY s.Created LIMIT 1 OFFSET 1").get()
  await until(()=>!!binding(),30000)
  writeFileSync(join(root,'data/policy.json'),JSON.stringify({...binding(),quota:8*1048576}),{mode:0o600})
  return binding()
}

async function storageTest(b,c) {
  const ownerPin = await pinSecondOwner()
  async function open(page) {
    if (!await page.locator('#connect-dialog').isVisible()) await page.touchscreen.tap(307,29)
    await page.locator('#pair-storage').tap({timeout:15000})
    await page.locator('#media-storage[open]').waitFor({timeout:10000})
  }
  const tab = (dialog,name) => dialog.getByRole('button',{name,exact:true}).click()
  await open(b)
  const box=b.locator('#media-storage')
  await box.getByText(/Owner verified/).waitFor({timeout:30000})
  await open(c)
  const guest=c.locator('#media-storage')
  await guest.getByText(/Read only/).first().waitFor({timeout:30000})
  assert.equal(await guest.getByText(/Owner verified/).count(),0)
  assert.equal(await guest.locator('option[value=remote]').isDisabled(),true)
  stage = 'Enable direct storage, verify scope, then revoke'
  b.on('dialog', dialog=>dialog.accept())
  const endpoint = [...authorizedPeers.values()][2]
  assert(endpoint)
  await owner({action:'directResources',endpoint,enabled:true})
  await tab(guest,'Refresh access')
  await tab(guest,'Storage')
  await guest.getByText('Your encrypted copies').waitFor()
  await tab(guest,'Access')
  assert.equal(await guest.getByText(/Owner verified/).count(),0)
  stage = 'Check native membership on the existing authenticated session'
  const membership = () => c.evaluate(async () => {
    const [source] = await sources()
    const session = JSON.parse(await client.webLinkedLibraryOpen(source.id))
    return JSON.parse(await client.webMeshRequest(session.handle,'GET','Bluefin/Connect/Storage','[]'))
  })
  const initial = await membership()
  assert(initial.direct && !initial.owned && initial.resources && initial.label.length === 12)
  console.log('Authenticated device reported direct membership and storage permission')
  const device = box.locator('article').filter({hasText: 'Bluefin '+initial.label})
  await device.locator('.device-permissions summary').click()
  await device.getByText('Add to storage group',{exact:true}).click()
  await box.getByText(/Storage group member/).waitFor()
  assert((await membership()).owned)
  stage = 'Passkey group controls and operator storage ceiling'
  await box.getByText('Make the storage group read only',{exact:true}).click()
  await box.getByText('Allow resources for the storage group',{exact:true}).waitFor()
  assert(!(await membership()).resources)
  await box.getByText('Allow resources for the storage group',{exact:true}).click()
  await box.getByText('Make the storage group read only',{exact:true}).waitFor()
  assert((await membership()).resources)
  await tab(box,'Storage')
  const limit = box.getByLabel('Space for encrypted downloads')
  await limit.selectOption('4194304')
  await box.getByText('Apply limit',{exact:true}).click()
  await box.getByText(/of 4.0 MiB used/).waitFor()
  assert.equal((await membership()).quota,4194304)
  await tab(box,'Access')
  await device.locator('.device-permissions summary').click()
  await device.getByText('Remove from storage group').click()
  await box.getByText('Remove from storage group').waitFor({state:'detached'})
  await device.waitFor()
  assert(!(await membership()).owned)
  stage = 'Cross-block remote download and restore'
  await tab(box,'Storage')
  await box.getByLabel('Download media to').selectOption('remote')
  await box.getByText('Done',{exact:true}).click()
  await b.evaluate(async()=>{
    const sample=new Uint8Array(1048651).fill(123)
    await window.bluefinLocalDownloads.save(new Response(sample,{headers:{'content-type':'text/plain'}}),'private-example.txt')
  })
  await open(b)
  await tab(box,'Storage')
  await box.getByText(/private-example/).first().waitFor()
  const remoteDir=join(root,'data',ownerPin.verifier)
  const file = ext=>readFileSync(join(remoteDir,readdirSync(remoteDir).find(f=>f.endsWith(ext))))
  assert(!file('.data').includes(Buffer.alloc(100,123)))
  assert(!file('.index').includes('private-example'))
  await box.getByText('Copy to this browser').click()
  await box.getByText('Encrypted copy saved on this device.').waitFor()
  await box.getByText('Delete linked copy').click()
  await box.getByText('No copies saved here yet.').waitFor()
  assert.equal(readdirSync(remoteDir).length,0)
  await tab(box,'Access')
  await owner({action:'directResources',endpoint,enabled:false})
  await tab(guest,'Refresh access')
  await guest.getByText(/Read only/).first().waitFor()
  assert(!(await membership()).resources)
  for(const dialog of [box,guest])await dialog.getByText('Done',{exact:true}).click()
  console.log('Verified pinned owner, grant and withdrawal, encrypted two-block download, restore and deletion')
}

function storageFixture() {
  const {account} = db.prepare('SELECT UserId account FROM BluefinMeshSessions LIMIT 1').get()
  writeFileSync(join(root,'data/policy.json'),JSON.stringify({
    account,verifier:'5'.repeat(64),quota:'unlimited'
  }),{mode:0o600})
  const records = () => readdirSync(join(root,'data'),{withFileTypes:true})
    .filter(d=>d.isDirectory() && /^[0-9a-f]{64}$/.test(d.name))
    .flatMap(d=>readdirSync(join(root,'data',d.name)).filter(f=>f.endsWith('.data'))
      .map(f=>join(root,'data',d.name,f)))
  const save = (page, quota = 10000000)=>page.evaluate(async quota=>{
    Object.defineProperty(navigator.storage,'estimate',{
      configurable:true,value:async()=>({quota,usage:0})
    })
    const sample = new Uint8Array(1048651).fill(90)
    await window.bluefinLocalDownloads.save(new Response(sample,{
      headers:{'content-type':'text/plain','content-length':String(sample.length)}
    }),'encrypted fixture.txt')
  }, quota)
  return {records,save}
}

async function friendStorageTest(friend, guest) {
  const {records,save} = storageFixture()
  stage = 'Friend has room for their own encrypted download'
  await save(friend)
  assert.equal(records().length, 0)
  stage = 'Friend uses sponsored storage when their device is full'
  await save(friend, 0)
  assert.equal(records().length, 1)
  const [record] = records()
  const bytes = readFileSync(record)
  assert.equal(bytes.length, 1048651+56)
  assert(!bytes.includes(Buffer.alloc(256,90)))
  assert(!readFileSync(record.replace('.data','.index')).includes(Buffer.from('encrypted fixture')))
  stage = 'Read-only guest cannot use sponsored storage'
  await save(guest, 0)
  assert.deepEqual(records(), [record])
  assert(readFileSync(record).equals(bytes))
  console.log('Friend kept the first save locally and used encrypted server storage when full. Guest wrote no server data.')
}

// In this fixture the server owns the library, the first browser has a
// direct grant, and the second receives separate library approval.
async function automaticStorageTest(direct) {
  stage = 'Private download destination after direct approval'
  await until(()=>!!db.prepare('SELECT count(*) n FROM BluefinPasskeyLibraries').get().n)
  const {records,save} = storageFixture()
  await save(direct)
  assert.equal(records().length,0)
  await assert.rejects(owner({action:'directResources',enabled:true}),/Library owner command failed/)
  await owner({action:'directResources',enabled:true,endpoint:[...authorizedPeers.values()][0]})
  await save(direct)
  assert.equal(records().length,1)
  const bytes = readFileSync(records()[0])
  assert.equal(bytes.length,1048651+56)
  assert(!bytes.includes(Buffer.alloc(256,90)))
  assert(!readFileSync(records()[0].replace('.data','.index')).includes(Buffer.from('encrypted fixture')))
  console.log('Direct grant saved two encrypted blocks on the test server')
  const introduced = await receive('B', await issue(direct, 'A'), 2, direct)
  stage = 'Read-only second grant and direct grant revocation'
  await save(introduced)
  assert.equal(records().length,1)
  assert.equal((await owner({action:'directResources',enabled:false})).directResources,false)
  await save(direct)
  assert.equal(records().length,1)
  console.log('An independent grant and a revoked storage grant both kept downloads in the browser')
}

const root = mkdtempSync(join(bridge ? '/tmp' : tmpdir(), 'bluefin-handoff-'))
try {
  const first = await startFixture()
  stage = 'Chromium startup'
  await startBrowser()
  const timer = setTimeout(() => browser.close(), 420000)
  timer.unref()
  const a = await receive('A', first, 1)
  if (requireLan) {
    stage = 'Open a direct path to the authenticated fixture'
    await until(() => a.evaluate(() => window.lanChannel?.readyState === 'open'), 40000)
    await verifyMedia(a, 'Direct library', false, true)
  }
  if (env.BLUEFIN_TEST_HOME_PREVIEW === '1') {
    stage = 'Encrypted Home cache after owner verification'
    await until(() => a.evaluate(async () => {
      const db = await new Promise((resolve,reject) => {
        const req = indexedDB.open('bluefin-mesh-v1-' + bluefinConnectStorage.namespace)
        req.onsuccess = () => resolve(req.result)
        req.onerror = () => reject(req.error)
      })
      try {
        return await new Promise((resolve,reject) => {
          const req = db.transaction('vault').objectStore('vault').get('recent-home')
          req.onsuccess = () => resolve(req.result?.bytes instanceof ArrayBuffer && req.result.bytes.byteLength > 150)
          req.onerror = () => reject(req.error)
        })
      } finally { db.close() }
    }), 40000)
    assert(await a.evaluate(async () => (await platform.recentMeshHome('0'.repeat(64))) === undefined))
    console.log('Protected Home metadata saved. Different account scope returned no rows.')
  }
  if (env.BLUEFIN_TEST_INVITE_RESTORE === '1') {
    stage = 'Restore verified Home while a 24-hour invitation is open'
    await a.touchscreen.tap(307,29)
    await a.locator('#pair-duration summary').tap()
    await a.locator('#pair-expiry').selectOption('86400')
    await a.locator('#pair-show').tap()
    await a.locator('#pair-qr[src]').waitFor({state:'attached'})
    const original = await a.locator('#pair-link').inputValue()
    assert(original.length > 0)
    // Hold only this test's disposable library. A retry must preserve the
    // profile, keep Home private and finish with the original invitation.
    assert(server.kill('SIGSTOP'))
    try {
      await a.reload({waitUntil:'domcontentloaded'})
      await a.locator('#unlock').tap()
      await a.locator('#retry-library').waitFor({timeout:30000})
      assert(await a.locator('#load-progress:indeterminate').isVisible())
      assert.match(await a.locator('#unlock').innerText(),/Profile unlocked/)
      assert(!(await a.locator('#gate').innerText()).includes('Bluefin Relay Fixture'))
      await a.locator('#retry-library').tap()
      assert(await a.locator('#retry-library').isDisabled())
    } finally {
      server.kill('SIGCONT')
    }
    await a.locator('#gate').waitFor({state:'detached',timeout:90000})
    await loadClient(a)
    await verifyMedia(a,'Restored library with invitation open')
    await a.touchscreen.tap(307,29)
    await a.locator('#pair-qr[src]').waitFor({state:'attached'})
    assert(original === await a.locator('#pair-link').inputValue(), 'Invitation changed on reload')
    stage = 'Close Connect and play from the restored Home with the invitation still active'
    await a.locator('#pair-close').tap()
    await a.locator('#connect-dialog').waitFor({state:'hidden'})
    await a.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
    await playFromHome(a)
    checkGrants(1)
    assert.deepEqual(failures,[])
    clearTimeout(timer)
    console.log('Home reopened with the same library and the original invitation still open.')
  } else if (automaticStorage) {
    await automaticStorageTest(a)
    assert.deepEqual(failures, [])
    clearTimeout(timer)
  } else if (env.BLUEFIN_TEST_LIBRARY_PLAYBACK === '1' || ownerPlayback) {
    let viewer = a
    if (ownerPlayback) {
      viewer = await receive('B', await issue(a,'A'), 2, a)
      await pinSecondOwner()
      await a.context().close()
    }
    stage = 'Play a connected library movie from Home after reopening'
    await viewer.reload()
    await unlock(viewer)
    await until(() => viewer.evaluate(async () => (await sources()).length === 1), 30000)
    await wait(4200)
    const responses = []
    viewer.on('response', res => {
      if (new URL(res.url()).pathname.startsWith('/bluefin-media/')) responses.push(res.status())
    })
    if (roomEnd) await viewer.evaluate(() => {
      bluefinPreferences.setItem('bluefin.gpui.rooms','on')
      window.duplicateSurfaces = false
      window.controlObserver = new MutationObserver(() => {
        if (document.querySelector('#bf-room[data-ready]') && document.querySelector('#bf-tv[data-flat]:not([hidden])'))
          window.duplicateSurfaces = true
      })
      controlObserver.observe(document.body, {subtree:true, childList:true, attributes:true,
        attributeFilter:['data-flat','hidden','data-ready']})
    })
    await playFromHome(viewer)
    if (roomEnd) {
      stage = 'Retire and replay a connected movie without replacing the seated Den'
      const room = viewer.locator('#bf-room[data-ready]')
      await room.waitFor({timeout:45000})
      assert.equal(await viewer.evaluate(() => {
        controlObserver.disconnect()
        return duplicateSurfaces
      }), false, 'Only one transport can own the picture')
      await room.locator('[data-key=room-0]').evaluate(button => button.click())
      await viewer.waitForSelector('#bf-room[data-interior="0"]', {timeout:45000})
      await wait(2000)
      const original = await room.elementHandle()
      await viewer.evaluate(() => {
        const media = document.querySelector('#media')
        window.roomEvents = []
        for (const ev of ['error', 'ended', 'emptied', 'playing', 'seeking', 'seeked']) {
          media.addEventListener(ev, () => roomEvents.push([ev,media.error?.code, media.currentTime]))
        }
        media.currentTime = media.duration - 2
      })
      const replay = room.locator('[data-action="guide:replay"]')
      await replay.waitFor({timeout:30000})
      assert(await original.evaluate(r => r === document.querySelector('#bf-room[data-retired][data-interior="0"]')))
      assert(await viewer.evaluate(() => document.querySelector('#media').readyState === 0))
      assert.equal(await replay.textContent(), 'Replay', JSON.stringify(await viewer.evaluate(() => roomEvents)))
      await wait(600)
      if (await room.getAttribute('data-idle') !== null) await viewer.touchscreen.tap(190,239)
      await replay.tap({timeout:8000})
      await viewer.waitForFunction(() => {
        const v = document.querySelector('#media')
        return !v.paused && v.videoWidth && v.currentTime > 0 && v.currentTime < 8
      }, null, {timeout:30000})
      assert(await original.evaluate(r => r === document.querySelector('#bf-room[data-interior="0"]:not([data-retired])')))
      console.log('The seated Den survived a real end, source release and Replay')
    }
    assert(responses.some(code => code === 200 || code === 206))
    if (ownerPlayback) {
      assert(db.prepare("SELECT count(*) n FROM FerrofinPlaybackSessions WHERE Container='mkv' AND TargetContainer='ts'").get().n > 0)
      checkGrants(2)
      console.log('Introduced owner passkey played MKV via HLS after the introducing device closed')
    }
    assert.deepEqual(failures, [])
    console.log('Home Play decoded moving library video for four seconds after reopening')
  } else if (env.BLUEFIN_TEST_OPENING === '1') {
    stage = 'Keep one launch surface during a stalled player download'
    await a.addInitScript(() => {
      const read = window.fetch
      window.fetch = async function(url, ...rest) {
        if (String(url).endsWith('bluefin.wasm.bin')) await new Promise(resolve => { window.releasePlayer = resolve })
        return read.call(this,url,...rest)
      }
    })
    await a.evaluate(async () => {
      await caches.delete('bluefin-player-v1')
      localStorage.removeItem('bluefin-player-v1')
    })
    await a.reload({waitUntil:'domcontentloaded'})
    assert.equal(await a.locator('#opening-titles').count(),0)
    await a.locator('#unlock').click()
    await a.locator('#gate[data-opening] #load-progress').waitFor({timeout:8000})
    await a.locator('#restart').waitFor({timeout:10000})
    assert.equal(await a.locator('body > canvas').count(),0)
    assert.equal(await a.locator('#opening-titles').count(),0)
    assert(!(await a.locator('#gate').innerText()).includes('Bluefin Relay Fixture'))
    assert.match(await a.locator('#unlock').innerText(), /0 B\/s/)
    console.log('Stalled player kept the launch screen, zero transfer speed and no list of titles')
    await a.locator('#restart').click()
    await a.locator('#unlock:enabled').waitFor()
    assert.equal(await a.locator('#opening-titles').count(),0)
    console.log('Lock returned to the passkey')
    checkGrants(1)
    clearTimeout(timer)
  } else if (env.BLUEFIN_TEST_SLOW_RESTORE === '1') {
    stage = 'Automatic Home after unlocking a saved library over a constrained relay'
    await a.addInitScript(() => {
      const stats = window.homeTiming = {canvas:0, reads:[], firstRead:0, saved:0, incoming:0, outgoing:0, frames:0, opens:0}
      let handoff
      Object.defineProperty(window, 'bluefinHomeProgress', {
        configurable: true,
        set(value) {
          handoff = (waiting, done, total, rate) => {
            if (!waiting) stats.ready ||= performance.now()
            return value(waiting, done, total, rate)
          }
        },
        get() { return handoff }
      })
      new MutationObserver(() => {
        if (document.querySelector('#opening-titles')) stats.list = true
        if (!document.querySelector('#gate') && stats.canvas) stats.reveal ||= performance.now()
      }).observe(document,{childList:true,subtree:true})
      const observer = new MutationObserver(() => {
        if (!document.querySelector('canvas')) return
        stats.canvas = performance.now()
        observer.disconnect()
      })
      observer.observe(document,{childList:true,subtree:true})
      const get = IDBObjectStore.prototype.get, put = IDBObjectStore.prototype.put
      IDBObjectStore.prototype.get = function(key) {
        if (key === 'recent-home' && stats.canvas) {
          stats.firstRead ||= performance.now()
          stats.reads.push([performance.now(),stats.incoming,stats.outgoing])
        }
        return get.call(this,key)
      }
      IDBObjectStore.prototype.put = function(...args) {
        if (args[1] === 'recent-home') stats.saved ||= performance.now()
        return put.apply(this,args)
      }
      // Shape only the synthetic profile's encrypted relay. One shared
      // 512 kbit/s downlink, 256 kbit/s uplink and 125 ms each way,
      // in addition to real relay latency. No frames or keys are logged.
      const Native = window.WebSocket
      let incoming = 0, outgoing = 0
      window.WebSocket = class extends Native {
        constructor(...args) {
          super(...args)
          stats.opens++
          this.addEventListener('message', event => {
            if (!event.isTrusted) return
            event.stopImmediatePropagation()
            const bytes = event.data.byteLength ?? event.data.size ?? event.data.length
            stats.incoming += bytes
            stats.frames++
            const now = performance.now()
            incoming = Math.max(incoming,now) + bytes/64
            setTimeout(() => {
              if (this.readyState === Native.OPEN) this.dispatchEvent(new MessageEvent('message', {data:event.data,origin:event.origin}))
            }, 125 + incoming-now)
          },true)
        }
        send(data) {
          // The WASM buffer may be reused immediately after send returns.
          data = ArrayBuffer.isView(data) ? new Uint8Array(data.buffer,data.byteOffset,data.byteLength).slice() : structuredClone(data)
          const bytes = data.byteLength ?? data.size ?? data.length
          stats.outgoing += bytes
          const now = performance.now()
          outgoing = Math.max(outgoing,now) + bytes/32
          setTimeout(() => { if (this.readyState === Native.OPEN) super.send(data) },125 + outgoing-now)
        }
      }
    })
    for(let i=0;i<Number(env.BLUEFIN_TEST_REPEATS || '2');i++) {
      await a.reload({waitUntil:'domcontentloaded'})
      await unlock(a)
      const start = await a.evaluate(()=>homeTiming.canvas)
      assert(start>0)
      const monitor = setInterval(async () => {
        const sample = await a.evaluate(()=>({...homeTiming})).catch(()=>null)
        if (sample) console.log('Waiting on Home',JSON.stringify(sample))
      }, 10000)
      monitor.unref()
      await until(()=>a.evaluate(()=>homeTiming.firstRead>0),60000)
      clearInterval(monitor)
      const end = await a.evaluate(()=>({...homeTiming}))
      assert(!end.list)
      assert(end.frames > 0 && end.firstRead > start, 'No verified peer or cache read')
      assert(end.ready >= end.firstRead && end.reveal >= end.ready, 'Gate exposed public Home during reconnect')
      assert.equal(end.reads.length,1,'Read the Home snapshot more than once')
      console.log('Return',i+1,'verified Home visible ms after canvas',Math.round(end.reveal-start))
      assert.equal(end.saved,0,'A fresh Home should not be rewritten on restore')
      await verifyMedia(a,'Throttled saved library')
    }
    checkGrants(1)
    assert.deepEqual(failures,[])
    clearTimeout(timer)
  } else if (env.BLUEFIN_TEST_PASSKEY_RETURN === '1') {
    stage = 'Library registered with passkey'
    await until(() => db.prepare('SELECT count(*) n FROM BluefinPasskeyLibraries').get().n === 1,40000)
    await freshSession(a,1)
    assert(await a.evaluate(() => window.revoke()))
    assert.equal(db.prepare('SELECT count(*) n FROM BluefinPasskeyLibraries').get().n,0)
    await freshSession(a,0)
    checkGrants(1,1)
    console.log('Passkey restored library and playback with an empty browser. Revocation blocked subsequent recovery.')
    clearTimeout(timer)
  } else {
  await restore(a, 'A after reload', 1)
  if (earlyReload) {
    assert.equal((await owner({action:'autoShareLibrary',enabled:false})).autoShareLibrary,false)
  }
  const b = await receive('B', await issue(a, 'A'), 2, a)
  if (friends) {
    await restore(b,'B after reload',1)
    const c = await receive('C',await issue(b,'B'),3,b)
    await friendStorageTest(b,c)
    const grants = db.prepare("SELECT a.FriendAccess,v.CanRequest,v.CanStore FROM BluefinDeviceAccess a JOIN BluefinSessionViewers v ON a.SessionId=v.SessionId ORDER BY a.FriendAccess DESC").all()
    assert.deepEqual(grants.map(row => Object.values(row)),[[1,1,1],[0,0,0]])
    if (env.BLUEFIN_TEST_WITHDRAW === '1') {
      await restore(c,'C before withdrawal',1,true)
      await withdrawFromOwner(a,2)
      console.log('Withdrew B and the delegated C session. A retained playback and its device link.')
    } else {
      await a.context().close()
      await b.context().close()
      await restore(c,'C after both issuers closed',1,true)
      checkGrants(3)
    }
    assert.deepEqual(failures, [])
    clearTimeout(timer)
    console.log('A shared one library with B. B invited a read-only guest with no request or storage rights.')
  } else if (bridge) {
    const view = await owner({action:'status'})
    assert.equal(view.peers.length,2)
    assert.equal(view.autoShareLibrary,false)
    assert(await b.evaluate(async () => {
      const r = JSON.parse(JSON.parse(await platform.loadMeshLibraryLinks()).value).receivers
      return r.length === 1 && !r[0].introducedBy && r[0].adopted
    }))
    if (env.BLUEFIN_TEST_FORWARD === '1') {
      assert(!earlyReload)
      stage = 'Disable the fixture library path only in the receiving browser'
      const pin = await a.evaluate(async () => JSON.parse(JSON.parse(await platform.loadMeshVault()).value).state.descriptor.server.endpoint_id)
      assert.equal(pin.length,32)
      // Only drop outgoing relay frames addressed to the synthetic library.
      // The other browser retains its original route to this fixture.
      await b.evaluate(() => sessionStorage.setItem('interrupt-fixture-path','1'))
      await b.addInitScript(target => {
        if (!sessionStorage.getItem('interrupt-fixture-path')) return
        sessionStorage.removeItem('interrupt-fixture-path')
        window.dropped=0
        const send = WebSocket.prototype.send
        WebSocket.prototype.send = function(data) {
          if (window.allowLibrary) return send.call(this,data)
          const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) :
            ArrayBuffer.isView(data) ? new Uint8Array(data.buffer,data.byteOffset,data.byteLength) : []
          for(let i=0; i<16 && i+32<=bytes.length;i++) {
            if (target.every((v,j)=>bytes[i+j]===v)) {window.dropped++;return}
          }
          return send.call(this,data)
        }
      },pin)
      await restore(b,'Only one linked browser can reach the library',1,true)
      const count=await b.evaluate(()=>{window.allowLibrary=true;return window.dropped})
      assert(count>0,'No fixture route interruption observed')
      console.log('Played over one peer with the original route blocked. Dropped fixture datagrams',count)
    }
    if (!earlyReload) await a.context().close()
    if (env.BLUEFIN_TEST_FORWARD === '1') {
      await verifyMedia(b,'Same tab after forwarding peer shut down',true)
    }
    await restore(b,'Browser after the introducing device closed',1,true)
    checkGrants(2)
    clearTimeout(timer)
    console.log('Browser received library through a separate owner approval and played it after the intermediary closed')
    if (env.BLUEFIN_TEST_FUTURE_LINK === '1') {
      stage = 'A new direct device needs independent approval'
      const code = (await admin('POST','/Bluefin/Connect/Devices',{action:'issue',lifetimeSeconds:300})).code
      const c = await receive('C',code,3)
      const all = await owner({action:'status'})
      assert.equal(all.peers.length,3)
      assert.equal(all.autoShareLibrary,false)
      const saved = JSON.parse(db.prepare('SELECT Peers FROM BluefinDeviceLinkState').get().Peers)
      assert.equal(saved.library_handoffs.filter(h=>!h.automatic && h.approved && !h.removed).length,3)
      if (env.BLUEFIN_TEST_NETWORK_ROSTER === '1') {
        stage = 'A new direct member and approved member verify each other after the phone closes'
        const roster = page => page.evaluate(async () => {
          const view = JSON.parse(await client.webLinkedLibraries())
          return { recent: view.recent, reachable: view.reachable }
        })
        await until(async () => {
          const [left, right] = await Promise.all([roster(b),roster(c)])
          return left.recent > 0 && right.recent > 0 && left.reachable > 0 && right.reachable > 0
        }, 95000)
        const now = await owner({action:'status'})
        assert.equal(now.peers.length, 3)
        assert(now.recentlyContacted >= 2)
        console.log('Two separately linked devices mutually verified through the shared library with the original phone closed')
      }
      if (env.BLUEFIN_TEST_STORAGE) await storageTest(b,c)
      await c.context().close()
      stage = 'Shared library persisted under the second browser passkey'
      await until(() => db.prepare('SELECT count(*) n FROM BluefinPasskeyLibraries').get().n >= 2,40000)
      await freshSession(b,1)
      checkGrants(3)
      console.log('Three separate grants. The second browser restored by passkey alone.')
    }
  } else if (env.BLUEFIN_TEST_WITHDRAW === '1') {
    stage = 'Withdraw B from A after reload'
    await b.context().close()
    await withdrawFromOwner(a,1)
    assert.deepEqual(failures, [])
    clearTimeout(timer)
    console.log('Withdrew only B’s library grant while B was closed. A retained media access and the device link.')
  } else {
    const introduce = env.BLUEFIN_TEST_ALL_ONLINE === "1"

    // A guest cannot enroll C. The original owner must select C separately.
    if (!await a.locator('#connect-dialog').isVisible()) await a.touchscreen.tap(307,29)
    const c = await receive('C', await issue(a, 'A'), 3, a)
    if (introduce) {
      stage = 'B and C authenticate one another through A'
      await until(async () => {
        const seen = await Promise.all([b,c].map(page => page.evaluate(async () =>
          JSON.parse(await client.webLinkedLibraries()).reachable)))
        return seen.every(n => n === 1)
      }, 60000)
      console.log('Both participants independently verified the introduced peer')
      checkGrants(3)
    }
    await a.context().close()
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
          offers:journal.authorities?.length, approvals:journal.approvals?.length,
          links:document.querySelectorAll('#pair-devices article').length,
          justLinked:document.querySelector('#pair-devices')?.textContent.includes('Just linked'),
          canShare:document.querySelectorAll('#pair-devices article button.primary').length}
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
    const kill = setTimeout(() => server.kill('SIGKILL'), 60000)
    if (token) await admin('POST', '/System/Shutdown', undefined, 204).catch(() => server.kill())
    else server.kill()
    const [code, signal] = await done
    clearTimeout(kill)
    if (code !== 0) {
      console.error('Fixture shutdown failed', {code, signal})
      process.exitCode = 1
    }
  }
  rmSync(root, { recursive: true, force: true })
}
