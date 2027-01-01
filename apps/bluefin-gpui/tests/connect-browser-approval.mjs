// Exercise the actual browser owner with synthetic encrypted journals and
// a disallowed relay. No account, service worker or external network is used.
// node tests/connect-browser-approval.mjs chromium /path/to/site/assets/<build-id>
import {strict as assert} from 'node:assert'
import {createRequire} from 'node:module'
import {existsSync,readFileSync,readdirSync} from 'node:fs'
import {resolve,join} from 'node:path'
import {gunzipSync} from 'node:zlib'
const engine = process.argv[2]
assert(['chromium','webkit'].includes(engine))
const root = resolve(process.argv[3])
const origin = 'https://bluefin.mov'
const {relays} = JSON.parse(readFileSync(new URL('../../bluefin-universal/mesh-policy.json',import.meta.url)))
const wasm = gunzipSync(readFileSync(join(root,'bluefin.wasm.bin')))
const snippets = readdirSync(join(root,'snippets')).find(name=>name.startsWith('bluefin-universal-'))
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
try {
  const context = await browser.newContext({serviceWorkers:'block'})
  await context.routeWebSocket('**/*',ws=>ws.close())
  await context.route('**/*',route=>{
    const url = new URL(route.request().url())
    if (url.origin !== origin || route.request().method() !== 'GET') return route.abort()
    if (url.pathname === '/play') return route.fulfill({body:'<title>Local test</title>',contentType:'text/html'})
    if (url.pathname === '/module.wasm') return route.fulfill({body:wasm,contentType:'application/wasm'})
    if (!url.pathname.endsWith('.js')) return route.abort()
    const path = join(root,url.pathname)
    if (!existsSync(path)) return route.abort()
    return route.fulfill({path,contentType:'text/javascript'})
  })
  const page = await context.newPage()
  await page.addInitScript(()=>{
    Object.defineProperty(navigator,'credentials',{value:undefined})
    Object.defineProperty(globalThis,'PublicKeyCredential',{value:undefined})
  })
  // The static player's /play route exposes the same Wasm exports without
  // starting the GPUI window or its unrelated playback and discovery work.
  await page.goto(origin+'/play')
  const result = await page.evaluate(async ({snippets,relay})=>{
    const {browserProfile} = await import('/vault.js')
    const {connect} = await browserProfile(()=>{})
    globalThis.bluefinConnectStorage = connect
    const storage = await import('/snippets/'+snippets+'/device-links-platform.js')
    await storage.openDeviceLinkVault(true)
    const makePeer = n=>({endpoint_id:Array(32).fill(n),certificate_sha256:Array(32).fill(n+1)})
    const peers = [makePeer(3),makePeer(5),makePeer(7)]
    const profile = {version:1,seed:[...crypto.getRandomValues(new Uint8Array(32))],peers,
      issue:null,pending:null,issuer_state:null,
      peer_routes:peers.slice(0,2).map(peer=>({peer,relay_urls:['https://relay.example/'],direct_addresses:[]}))}
    await storage.saveDeviceLinkVault(0,JSON.stringify(profile))
    const api = await import('/bluefin_gpui.js')
    await api.default({module_or_path: '/module.wasm'})
    const send = async (operation, body = {})=>{
      for (let i=0;i<100;i++) {
        try { return JSON.parse(await api.webDeviceLinks(JSON.stringify({operation,...body}),true)) }
        catch (e) {
          if (!String(e).includes('Another device operation is still finishing')) throw e
          await new Promise(resolve=>setTimeout(resolve,30))
        }
      }
      throw Error('Owner still busy')
    }
    const denied = async (body,text)=>{
      try { await send('joinBrowser',body); return false }
      catch (e) { return String(e).includes(text) }
    }
    const state = await send('status')
    const [first,second,missing] = state.peers
    const request = first.browserRequest
    const coverage = {
      label:/^Bluefin [a-f0-9]{8} · [a-f0-9]{12}$/.test(state.browserLabel),
      distinct:!!request && !!second.browserRequest && request!==second.browserRequest,
      missing:!missing.browserRequest && await denied({id:missing.id,request},'Pair this browser'),
      unselected:await denied({id:first.id},'Invalid device operation'),
      mismatch:await denied({id:first.id,request:second.browserRequest},'linked device changed'),
      policy:await denied({id:first.id,request},'approved relay route'),
      noGrant:(await send('status')).peers.length===3 && JSON.parse(await storage.loadDeviceLinkVault()).revision===1,
    }
    globalThis.bluefinConnectStorage = {...connect,passkeyProfile:true}
    coverage.passkey = await denied({id:first.id,request},'remembered browser')
    globalThis.bluefinConnectStorage = {...connect,temporary:true}
    coverage.temporary = await denied({id:first.id,request},'remembered browser')
    globalThis.bluefinConnectStorage = connect
    const paused = await send('protocolsSuspend')
    coverage.paused = !paused.peers.some(p=>p.browserRequest) &&
      await denied({id:first.id,request},'resume Connect')
    const resumed = await send('protocolsResume')
    coverage.resumed = resumed.peers[0].browserRequest === request
    // Start the real recovery owner for a disposable saved NAS session. Stay
    // offline so a fresh owner reports offline immediately and cannot claim
    // the library was verified. No server or native consent is simulated.
    Object.defineProperty(navigator,'onLine',{value:false})
    const mesh = await import('/snippets/'+snippets+'/mesh-platform.js')
    await mesh.selectMeshStorage(true)
    const candidate = {version:1,seed:[...crypto.getRandomValues(new Uint8Array(32))]}
    const {seed} = JSON.parse(await mesh.loadOrCreateMeshInstallation(JSON.stringify(candidate)))
    const server = {service:'bluefin/connect/1',endpoint_id:Array(32).fill(11),
      server_certificate_sha256:Array(32).fill(12),direct_addresses:[],
      relay_urls:[relay]}
    const descriptor = {kind:'session',authentication:'mldsa65-device',id:'21'.repeat(32),
      userId:crypto.randomUUID(),username:'viewer',expiresAtUnixMs:Date.now()+60000,
      server,apiOrigin:'https://library.example'}
    const session = descriptor=>JSON.stringify({version:1,seed,state:{phase:'connected',descriptor,logout_id:null}})
    const saved = session(descriptor)
    await mesh.saveMeshVault(0,saved)
    const states = []
    addEventListener('bluefin-mesh-status',({detail})=>states.push(detail))
    const {handle} = JSON.parse(await api.webMeshResume(true))
    const offline = count=>states.length===count && states.every(s=>s.handle===handle && s.state==='offline')
    coverage.savedOwner = !!handle && offline(1)
    const hex = bytes=>[...bytes].map(b=>b.toString(16).padStart(2,'0')).join('')
    const identity = async server=>{
      const message = ['bluefin-mesh-server-v1',hex(server.endpoint_id),
        hex(server.server_certificate_sha256),server.service].join('\n')
      return hex(new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(message))))
    }
    const target = await identity(server)
    const pin = server=>send('requestMembership',{server,account:Array(32).fill(13),head:Array(32).fill(14)})
    await pin('ab'.repeat(32))
    coverage.unrelated = offline(1)
    await pin(target)
    for (let i=0;i<100 && states.length<2;i++) await new Promise(resolve=>setTimeout(resolve,20))
    coverage.freshOwner = offline(2)
    await pin(target)
    await api.webMeshResume(true)
    coverage.idempotent = offline(2)
    const record = JSON.parse(await mesh.loadMeshVault())
    coverage.sameGrant = record.revision===1 && record.value===saved && !globalThis.bluefinRemote
    // The saved grant can disappear between obtaining a handle and approving
    // membership. The owner must retire it instead of scheduling another dial.
    await api.webMeshSuspend(handle)
    const other = {...server,server_certificate_sha256:Array(32).fill(15)}
    await mesh.saveMeshVault(1,session({...descriptor,server:other,id:'22'.repeat(32)}))
    const next = JSON.parse(await api.webMeshResume(true))
    const retired = []
    addEventListener('bluefin-mesh-retired',({detail})=>retired.push(detail))
    await mesh.saveMeshVault(2,null)
    await pin(await identity(other))
    for (let i=0;i<100 && !retired.includes(next.handle);i++) await new Promise(resolve=>setTimeout(resolve,20))
    coverage.removed = retired.includes(next.handle) && states.filter(s=>s.handle===next.handle).length===1 &&
      JSON.parse(await api.webMeshResume(true)).kind==='empty'
    await api.webDeviceLinkPageExit()
    return coverage
  },{snippets,relay:relays[0]})
  assert(Object.values(result).every(Boolean),JSON.stringify(result))
  console.log(engine,'Wasm checked browser label, exact linked target, missing route, relay policy, profile restrictions, pause/resume, scoped library recovery and removal after a new membership pin.')
} finally { await browser.close() }
