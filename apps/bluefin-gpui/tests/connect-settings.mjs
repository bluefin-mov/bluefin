// Exercise both ways into the Connect management sheet with a local owner fixture.
// Block all network access, including the relay and the real library.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'
const engine = createRequire(import.meta.url)('playwright')[process.argv[2] || 'chromium']
const browser = await engine.launch()
try {
  const page = await browser.newPage({
    viewport: {width:390,height:844}, hasTouch:true, colorScheme:'dark', reducedMotion:'reduce'
  })
  const capture = async name => {
    if (process.env.BLUEFIN_RENDER_DIR) {
      await page.screenshot({path:process.env.BLUEFIN_RENDER_DIR+'/'+process.argv[2]+'-'+name+'.png'})
    }
  }
  const errors = []
  page.setDefaultTimeout(8000)
  page.on('pageerror',e=>errors.push(e.message))
  await page.route('**/*',route=>{
    const {origin,pathname} = new URL(route.request().url())
    if (origin!=='https://bluefin.mov') return route.abort()
    if (pathname==='/') return route.fulfill({
      contentType:'text/html',
      body:'<meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/style.css"><div id="arrival" hidden><svg class="fin"></svg></div><canvas></canvas>'
    })
    if (!['/connect.js','/vault.js','/files.js','/style.css','/inter-latin.woff2'].includes(pathname)) return route.abort()
    const root = pathname.endsWith('.woff2') ? '../assets/inter' : '../site'
    return route.fulfill({path:fileURLToPath(new URL(root+pathname,import.meta.url))})
  })
  await page.goto('https://bluefin.mov/')
  // Exercise real Web Crypto and IndexedDB in both engines. Concurrent
  // first opens must agree, and stale writers cannot undo a sign-out.
  const saved = await page.evaluate(async () => {
    const {browserProfile} = await import('/vault.js')
    let conflicts = 0
    const open = () => browserProfile(() => conflicts++)
    const [first, stale] = await Promise.all([open(),open()])
    if (first.connect.namespace !== stale.connect.namespace ||
        first.connect.rejoin || first.remote || first.saveProfile || first.updates) return
    first.preferences.setItem('bluefin.gpui.rememberLinks','false')
    await first.flush()
    stale.preferences.setItem('bluefin.gpui.rememberLinks','true')
    await stale.flush()
    if (conflicts !== 1) return
    const iv = crypto.getRandomValues(new Uint8Array(12))
    const data = await crypto.subtle.encrypt({name:'AES-GCM',iv}, first.connect.libraryKey,
      new TextEncoder().encode('test grant'))
    return {namespace:first.connect.namespace, iv:[...iv], data:[...new Uint8Array(data)]}
  })
  assert(saved)
  await page.reload()
  assert(await page.evaluate(async saved => {
    const {browserProfile} = await import('/vault.js')
    const {connect,preferences} = await browserProfile(() => {})
    if (!connect.restricted || connect.namespace !== saved.namespace ||
        preferences.getItem('bluefin.gpui.rememberLinks') !== 'false') return false
    const open = key => crypto.subtle.decrypt({name:'AES-GCM',iv:new Uint8Array(saved.iv)},
      key, new Uint8Array(saved.data))
    const clear = await open(connect.libraryKey)
    try { await open(connect.deviceKey); return false } catch {}
    return new TextDecoder().decode(clear) === 'test grant'
  }, saved))
  console.log('Browser link persistence, independent keys and stale-tab rejection passed.')
  await page.evaluate(async()=>{
    const ui = window.ui = await import('/connect.js')
    const files = window.files = await import('/files.js')
    const usage = {
      label:'Living room', account:'11aa22bb33cc', since:Date.now()-1000000, linked:Date.now()-6000000,
      last:Date.now()-12003, expires:Date.now()+9000000, calls:120, media:123456789,
      stored:56781234, plays:3, cpu:1800, denied:2
    }
    const device = {registration:'12'.repeat(16),device:'34'.repeat(32),direct:true,active:true,usage,enabled:true,rules:{}}
    const guest = {...device,direct:false,enabled:false,device:'56'.repeat(32),registration:'23'.repeat(16),usage:{...usage,label:'Work tablet'}}
    const waiting = {registration:'45'.repeat(16),device:'78'.repeat(32),active:false,direct:true,label:'Kitchen'}
    const old = {...guest,device:'89'.repeat(32),registration:'67'.repeat(16),usage:{label:'Family TV',expires:1}}
    const devices = [device,guest,waiting,old]
    window.mode = 'owner'
    window.bluefinPreferences = new Map()
    bluefinPreferences.getItem = key=>bluefinPreferences.get(key)
    bluefinPreferences.setItem = (key,value)=>bluefinPreferences.set(key,value)
    files.setStorageHost(async action=>{
      const a = JSON.parse(action)
      if (mode==='offline' || (mode==='fail' && a.op==='permission')) throw Error()
      if (mode==='viewer') return JSON.stringify({writable:false})
      if (mode==='long') guest.usage.label = 'Tablet'.repeat(30)
      if (a.op==='permission') {
        window.change = a
        device.rules[a.rule] = a.enabled
      }
      return JSON.stringify({
        used:56781234, quota:10000000000, writable:true, items:[],
        access:{default:true,automatic:true,ceiling:10000000000,devices,shares:[]}
      })
    },'1'.repeat(64))
    window.approvals = []
    ui.installConnect((action,value)=>{
      if (action==='joinBrowser') approvals.push(value)
      if (action==='close') ui.closeConnect()
      if (action==='storage') files.storageSettings()
    },()=> '')
    window.show = (direct,extra={})=>{
      if (direct) ui.manageConnect()
      ui.updateConnect(JSON.stringify({
        libraries:['Original library'],selectedLibrary:'Original library',peers:1,
        automatic:true,recent:1,libraryPath:'library',passkey:'saved',
        devices:[{label:'Office',incoming:['Music'],outgoing:['TV']}],...extra
      }))
    }
    show(true)
  })
  const box = page.locator('#media-storage')
  const tab = name=>box.getByRole('button',{name,exact:true}).click()
  const card = box.locator('article').filter({hasText:'Living room'})
  await card.waitFor()
  const checkFit = async name => {
    const dimensions = await box.evaluate(d=>{
      const body = d.querySelector('.settings-body')
      const frame = d.getBoundingClientRect()
      const header = d.querySelector('header').getBoundingClientRect()
      const done = d.querySelector('header button')
      const before = header.top
      const previous = body.scrollTop
      body.scrollTop = body.scrollHeight
      const visible = d.querySelector('header').getBoundingClientRect().top === before
      body.scrollTop = previous
      return [done.scrollWidth<=done.clientWidth+1,done.offsetHeight<=46,d.scrollWidth<=d.clientWidth+1,body.scrollWidth<=body.clientWidth+1,
        frame.top>=-1,frame.bottom<=innerHeight+1,header.bottom<frame.bottom,body.clientHeight>0,visible,
        getComputedStyle(document.querySelector('#connect-dialog')).visibility==='hidden',
        getComputedStyle(d).backgroundColor.startsWith('rgb(')]
    })
    assert(dimensions.every(Boolean),name+' '+JSON.stringify(dimensions))
  }
  await checkFit('Owner')
  await capture('access')
  await box.getByText('1 link on this browser').waitFor()
  const links = box.locator('.network-links')
  assert(await links.getByText('You share · TV').isVisible())
  await links.locator('summary').click()
  await page.evaluate(()=>show(false,{issuing:true}))
  assert.equal(await links.evaluate(el=>el.open),false)
  assert.equal(await links.locator('button').count(),0)
  assert.equal(await box.locator('.add-device').innerText(),'Return to invitation')
  await page.evaluate(()=>show(false))
  assert.equal(await links.getByRole('button',{name:'Remove device',includeHidden:true}).count(),1)
  await box.getByText(/2 approved.*1 pending.*1 expired/).waitFor()
  await box.getByText(/Direct link · Pending/).waitFor()
  await box.getByText(/Linked through another device · Expired/).waitFor()
  await card.locator('.device-permissions summary').click()
  await capture('permissions')
  const nickname = card.getByLabel('Device nickname')
  await nickname.fill('Living room TV')
  await nickname.blur()
  await card.getByRole('strong').filter({hasText:'Living room TV'}).waitFor()
  await page.setViewportSize({width:390,height:260})
  await nickname.focus()
  await checkFit('Nickname keyboard')
  await nickname.blur()
  await page.setViewportSize({width:390,height:844})
  await card.getByLabel('Convert media on the library server').uncheck()
  assert.deepEqual(await page.evaluate(()=>window.change), {
    op:'permission',device:'34'.repeat(32),registration:'12'.repeat(16),rule:'compute',enabled:false
  })
  assert.equal(await box.locator('article').filter({hasText:'Work tablet'}).getByLabel('Convert media on the library server').count(),0)
  await tab('Activity')
  await box.locator('summary').filter({hasText:'Living room'}).click()
  await box.getByText('11aa22bb33cc',{exact:true}).first().waitFor()
  await capture('activity')
  await box.locator('summary').filter({hasText:'Family TV'}).click()
  assert(!/NaN|Invalid Date|undefined/.test(await box.innerText()))
  assert(await box.getByText('Not reported',{exact:true}).count() > 1)
  await tab('Storage')
  await capture('storage')
  await tab('Access')
  await page.evaluate(()=>window.mode='long')
  await tab('Refresh access')
  await box.getByText('Tablet'.repeat(30)).first().waitFor()
  for (const [width,height] of [[390,844],[320,480],[844,390],[1366,768]]) {
    await page.setViewportSize({width,height})
    for (const name of ['Activity','Storage','Access']) {
      await tab(name)
      await checkFit(name+' at '+width)
      if (width===320) await capture('small-'+name)
    }
  }
  await tab('Done')
  await page.locator('#connect-dialog').waitFor({state:'hidden'})
  await page.setViewportSize({width:390,height:744})
  await page.evaluate(()=>show(false))
  assert.equal(await page.locator('#pair-message').innerText(),'Library connected')
  await capture('connect')
  await page.evaluate(()=>show(false,{libraryPath:null,message:'Library ready.'}))
  assert.equal(await page.locator('#pair-message').innerText(),'Library access saved')
  await page.evaluate(()=>show(false,{retrying:true}))
  assert.match(await page.locator('#pair-message').innerText(),/Reconnecting/)
  await page.evaluate(()=>show(false,{libraryPath:'peer'}))
  assert.match(await page.locator('#pair-message').innerText(),/through a linked device/)
  await page.evaluate(()=>show(false))
  await page.emulateMedia({colorScheme:'light'})
  await capture('light')
  await page.locator('#pair-storage').tap()
  await card.waitFor()
  await checkFit('Light')
  await capture('light-settings')
  await tab('Done')
  await box.waitFor({state:'detached'})
  await page.emulateMedia({colorScheme:'dark'})
  await page.locator('#pair-storage').tap()
  await card.waitFor()
  assert.equal(await card.getByLabel('Convert media on the library server').isChecked(),false)
  await page.evaluate(()=>window.mode='fail')
  await card.locator('summary').click()
  await card.getByLabel('Convert media on the library server').click()
  await box.getByText(/Couldn’t confirm/).waitFor()
  assert.equal(await card.getByLabel('Convert media on the library server').isChecked(),false)
  await page.evaluate(()=>window.mode='offline')
  await tab('Refresh access')
  await box.getByText(/Can’t reach/).waitFor()
  assert.equal(await box.locator('article:not(.peer)').count(),0)
  await tab('Activity')
  await box.getByText(/Activity is unavailable/).waitFor()
  await page.evaluate(()=>window.mode='viewer')
  await tab('Try again')
  await tab('Access')
  await box.getByText(/Read only for storage/).filter({visible:true}).waitFor()
  await tab('Storage')
  await box.getByText(/can’t save downloads/).waitFor()
  assert.equal(await box.locator('option[value=remote]').isDisabled(),true)
  await tab('Access')
  await box.locator('.add-device').click()
  await page.locator('#pair-show').waitFor()
  assert(await page.locator('#connect-dialog').isVisible())
  await page.locator('#pair-close').click()
  await page.evaluate(()=>{files.setStorageHost(null,''); show(true)})
  await box.getByText(/Open a linked library to see/).waitFor()
  await capture('empty')
  await tab('Done')
  await page.locator('#connect-dialog').waitFor({state:'hidden'})
  await page.evaluate(()=>show(false,{peers:0,devices:[],selectedLibrary:null,libraries:[],passkey:'',libraryPath:null}))
  await page.locator('#pair-storage').click()
  await box.waitFor()
  assert(await box.locator('.network-links').isHidden())
  await page.keyboard.press('Escape')
  await box.waitFor({state:'detached'})
  await page.locator('#pair-close').click()
  await page.evaluate(()=>{files.storageSettings()})
  await box.waitFor()
  assert.equal(await box.locator('nav').count(),0)
  await tab('Done')
  await page.evaluate(()=>files.requestSettings())
  await page.locator('#request-site').waitFor()
  await capture('request')
  await page.getByRole('button',{name:'Cancel'}).click()
  // Pairing alone must not request membership. Exercise the same controls
  // from both the Connect dialog and its Settings sheet, without a provider.
  await page.evaluate(async () => {
    Object.defineProperty(navigator,'credentials',{value:undefined})
    Object.defineProperty(globalThis,'PublicKeyCredential',{value:undefined})
    const {browserProfile} = await import('/vault.js')
    window.remembered = (await browserProfile(()=>{})).connect
    window.peers = [
      {label:'Bluefin 12345678',incoming:[],outgoing:[],browserRequest:'a'.repeat(64)},
      {label:'Bluefin 12345678',incoming:[],outgoing:[],browserRequest:'b'.repeat(64)},
      {label:'Bluefin 00000001',incoming:[],outgoing:[]}
    ]
    window.review = (extra={})=>show(false,{peers:3,devices:peers,passkey:'',libraries:[],
      selectedLibrary:null,libraryPath:null,browserLabel:'Bluefin 87654321 · aabbccddeeff',...extra})
    window.bluefinConnectStorage = {passkeyProfile:true}
    review()
  })
  const requestApproval = panel=>panel.getByRole('button',{name:'Request browser approval',exact:true})
  const connect = page.locator('#connect-dialog')
  assert.equal(await requestApproval(connect).count(),0)
  await page.evaluate(()=>{ui.closeConnect(); window.bluefinConnectStorage = {temporary:true}; review()})
  assert.equal(await requestApproval(connect).count(),0)
  await page.evaluate(()=>{ui.closeConnect(); window.bluefinConnectStorage = remembered; review()})
  assert.equal(await requestApproval(connect).count(),2)
  assert.match(await connect.innerText(),/Review browser.*Bluefin 87654321 · aabbccddeeff/)
  assert(!(await connect.innerText()).includes('b'.repeat(64)))
  assert.deepEqual(await page.evaluate(()=>approvals),[])
  await requestApproval(connect).first().evaluate(button=>{window.previousApproval = button})
  await page.evaluate(()=>{review({pending:true}); review(); previousApproval.click()})
  assert.deepEqual(await page.evaluate(()=>approvals),[])
  await requestApproval(connect).nth(1).tap()
  assert(await requestApproval(connect).nth(1).isDisabled())
  assert.deepEqual(await page.evaluate(()=>approvals),['b'.repeat(64)])
  await page.evaluate(()=>review({busy:true,browserApproval:peers[1].browserRequest}))
  assert.match(await connect.innerText(),/Waiting for approval/)
  assert.equal(await requestApproval(connect).count(),0)
  await page.evaluate(()=>review({error:true,message:'Browser approval unconfirmed.'}))
  assert(!(await connect.innerText()).includes('Browser approved'))
  await page.locator('#pair-storage').tap()
  await box.waitFor()
  if (!await links.evaluate(d=>d.open)) await links.locator('summary').click()
  assert.equal(await requestApproval(links).count(),2)
  for (const state of [{pending:true},{issuing:true},{busy:true},{received:true}]) {
    await page.evaluate(state=>review(state),state)
    assert.equal(await requestApproval(links).count(),0)
  }
  await page.evaluate(()=>review())
  await requestApproval(links).first().tap()
  assert.deepEqual(await page.evaluate(()=>approvals),['b'.repeat(64),'a'.repeat(64)])
  await page.evaluate(()=>review({busy:true,browserApproval:peers[0].browserRequest}))
  assert.match(await links.innerText(),/Waiting for approval/)
  await page.evaluate(()=>review({browserApproval:peers[0].browserRequest}))
  assert.match(await links.innerText(),/Browser approved.*[Ll]ibrar.*Remote/)
  await tab('Done')
  await box.waitFor({state:'detached'})
  assert.match(await connect.innerText(),/Browser approved/)
  assert.equal(await page.locator('#pair-find, #pair-recovery').filter({visible:true}).count(),0)
  await page.evaluate(()=>review({devices:peers.slice(1),peers:2,browserApproval:peers[0].browserRequest}))
  assert(!(await connect.innerText()).includes('Browser approved'))
  assert.equal(await requestApproval(connect).count(),1)
  await page.locator('#pair-close').click()
  console.log('Explicit remembered browser approval, exact peer selection, pending, failure and receipt states passed.')
  assert.deepEqual(errors,[])
  console.log('Connect status, access, permission recovery, offline and read-only states, mobile keyboard, storage and both entry points passed')
} finally { await browser.close() }
