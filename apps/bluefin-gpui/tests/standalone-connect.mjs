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
let site = live ? null : resolve(process.argv[2])
const nearby = process.argv.includes('--nearby')
const short = nearby || process.argv.includes('--short')
const photo = process.argv.includes('--photo')
const upload = photo || process.argv.includes('--image')
const textFile = process.argv.includes('--file')
const typing = process.argv.includes('--type')
const paste = process.argv.includes('--paste')
const manual = process.argv.includes('--manual')
// The recipient can save a private code or a QR while the issuer is away.
const replaceSaved = process.argv.includes('--replace-saved')
const restartRecipient = replaceSaved || process.argv.includes('--restart-recipient')
const resume = restartRecipient || process.argv.includes('--resume')

const headers = {}
if (site) for (const rule of readFileSync(join(site,'_headers'),'utf8').split('\n').slice(1)) {
  if (!rule.startsWith('  ')) break
  const i = rule.indexOf(':')
  headers[rule.slice(2,i)] = rule.slice(i+1).trim()
}
const mime = {'.woff2':'font/woff2','.svg':'image/svg+xml','.js':'text/javascript','.html':'text/html','.css':'text/css','.png':'image/png','.json':'application/json'}
// Chromium's headless Ozone backend uses an in-memory clipboard. Never
// connect this test process to a user's Wayland, X or desktop session.
const continuous = process.argv.includes('--continuous')
const shortcut = process.argv.includes('--shortcut')
const clipboard = process.argv.includes('--clipboard') || shortcut
if (clipboard) assert(process.platform === 'linux')
const isolated = {...process.env}
for (const key of ['DISPLAY','WAYLAND_DISPLAY','DBUS_SESSION_BUS_ADDRESS']) delete isolated[key]
const browser = await chromium.launch({headless:true,env:isolated,args:[
  ...(clipboard ? ['--ozone-platform=headless'] : []),
  '--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader','--enable-webgl',
  '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface',
  '--disable-background-timer-throttling','--disable-renderer-backgrounding','--disable-backgrounding-occluded-windows',
  ...(live && process.env.BLUEFIN_EDGE_IP ? ['--host-resolver-rules=MAP bluefin.mov '+process.env.BLUEFIN_EDGE_IP] : [])
]})
let failures = 0
const relay = new Set(['use1-1.relay.n0.iroh.link', 'usw1-1.relay.n0.iroh.link'])
async function fresh(link = '', nearbyCode) {
  const ctx = await browser.newContext({serviceWorkers:'block',viewport:{width:390,height:844},isMobile:true,hasTouch:true,colorScheme:'dark'})
  if (clipboard) await ctx.grantPermissions(['clipboard-read','clipboard-write'],{origin})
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
  if (nearbyCode) await ctx.addInitScript(code=>{
    // Only the OS picker and GATT read are substituted. The locator and
    // matching connection come from the live peer.
    Object.defineProperty(navigator,'bluetooth',{value:{async requestDevice({filters}) {
      const gatt={
        async connect(){return gatt},
        async getPrimaryService(id){
          if(id!==filters[0].services[0] || id!=='3f651383-d533-4de7-9fe2-8047ea85866f') throw Error()
          return {async getCharacteristic(uuid){
            if(uuid!=='7fbbbbbd-957e-4136-950c-cd3fea359972') throw Error()
            return {async readValue(){return new DataView(new TextEncoder().encode(code.replace('-','')).buffer)}}
          }}
        },
        disconnect(){window.disconnected=true}
      }
      return {gatt}
    }}})
  },nearbyCode)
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
  // The native Connect dialog intentionally hides the canvas on link launch.
  await page.locator('canvas').first().waitFor({state:'attached',timeout:30000})
  await wait(1200)
  await page.evaluate(async()=>{
    const src = [...document.scripts].find(s=>s.src.endsWith('/boot.js')).src
    globalThis.api = await import(new URL('bluefin_gpui.js',src).href)
  })
}
async function read(page) {
  if (!await page.locator('#pair-advanced').evaluate(e=>e.open)) await page.locator('#pair-advanced summary').tap()
  await page.locator('#pair-qr').evaluate(img=>img.scrollIntoView({block:'center'}))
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
  console.log('Empty browser unlocked',await a.evaluate(()=>new URL([...document.scripts].find(s=>s.src.endsWith('/boot.js')).src).pathname.split('/')[2]))
  if (!continuous) await a.context().setOffline(true)
  await a.touchscreen.tap(307,29)
  await a.locator('#pair-show').waitFor({timeout:6000})
  if (process.env.BLUEFIN_QA_CAPTURE) await a.screenshot({path:join(process.env.BLUEFIN_QA_CAPTURE,'connect.png')})
  assert.equal(await a.locator('#pair-expiry').inputValue(),'1800')
  if(process.argv.includes('--duration')){
    await a.locator('#pair-duration summary').tap()
    await a.locator('#pair-expiry').selectOption('custom')
    await a.locator('#pair-unit').selectOption('1')
    await a.locator('#pair-length').fill('29')
    await a.locator('#pair-show').tap()
    await a.locator('#pair-message.problem').waitFor()
    assert.equal(await a.locator('#pair-link').inputValue(),'')
    await a.locator('#pair-length').fill('30')
    await a.locator('#pair-show').tap()
    await a.locator('#pair-qr[src]').waitFor({state:'attached'})
    assert.match(await a.locator('#pair-time').textContent(),/sec left/)
    await a.locator('#pair-stop').tap()
    await a.locator('#pair-show').waitFor()
    await a.locator('#pair-expiry').selectOption('86400')
  }
  await a.evaluate(()=>Object.defineProperty(navigator,'canShare',{value:data=>data.files?.[0]?.type === 'image/png'}))
  await a.evaluate(()=>Object.defineProperty(navigator,'share',{value:async data=>{
    if (data.files) window.pngOnly=data.files[0].type==='image/png' && data.files.length===1 && !data.url && !data.text
    if (data.text) window.codeOnly=data.text===document.querySelector('#pair-code').value && !data.url && !data.files
    window.linkOnly=!!data.url && !data.files && data.url===document.querySelector('#pair-link').value
  }}))
  const t = Date.now()
  await a.locator('#pair-show').tap()
  await a.locator('#pair-qr[src]').waitFor({state:'attached',timeout:5000})
  await a.locator('#pair-system').tap()
  assert(await a.evaluate(()=>window.linkOnly), 'Share must send the same private link, without a file')
  await a.locator('#pair-advanced summary').tap()
  await a.locator('#pair-send-code').tap()
  await a.locator('#pair-send-qr').tap()
  await a.locator('#pair-advanced summary').tap()
  assert(await a.evaluate(()=>window.pngOnly && window.codeOnly), 'Share only the selected invitation format')
  await a.locator('#pair-body').evaluate(e=>{e.scrollTop=0})
  if(process.argv.includes('--duration'))assert.match(await a.locator('#pair-time').textContent(),/2[34] hr/)
  console.log(continuous?'QR rendered online in':'QR rendered offline in',Date.now()-t,'ms from tap dispatch')

  let link
  for(let i=0; i<20 && !link;i++) { await wait(110);link=await read(a) }
  assert(link,'No scannable QR on the offline phone screen')
  console.log('Phone screen decoded after', Date.now()-t,'ms including capture and decoding')
  await a.context().setOffline(false)
  const initial = await state(a)
  assert(initial.libraries===0 && initial.paired===0 && initial.issuing && initial.key?.length===30, 'Missing local code on fresh profile')
  if (!continuous) {
    await a.reload()
    await unlock(a)
    await a.touchscreen.tap(307,29)
    try {
      await a.locator('#pair-qr[src]').waitFor({state:'attached',timeout:9000})
    } catch (error) {
      console.log('After reload',await a.evaluate(()=>({
        modal:!!document.querySelector('#connect-dialog')?.open,
        exposed: [...document.querySelectorAll('#connect-dialog [id]')].filter(e=>e.getClientRects().length>0).map(e=>e.id),
        hasQR:!!document.querySelector('#pair-qr')?.src,
        hasError:!!document.querySelector('#pair-message.problem')
      })))
      throw error
    }
    assert(link===await a.locator('#pair-link').inputValue(),'Reload changed the invitation')
    let restored
    for (let i = 0; i<8 && !restored; ++i) { await wait(130); restored=await read(a) }
    assert(link===restored,'Restored invitation is not readable on the screen')
    console.log('Same QR recovered after closing the issuing document')
  } else console.log('Using the original page without reloading')
  if (process.argv.includes('--stop')) {
    await a.locator('#pair-stop').tap()
    await a.locator('#pair-show').waitFor({timeout:8000})
    assert.equal(await a.locator('#pair-qr[src]').count(),0)
    assert.equal(await a.locator('#pair-link').inputValue(),'')
    assert.equal(await a.locator('#pair-code').inputValue(),'')
    assert(!(await state(a)).issuing)
    await a.locator('#pair-show').tap()
    await a.locator('#pair-qr[src]').waitFor({state:'attached',timeout:5000})
    const replacement = await a.locator('#pair-link').inputValue()
    assert(replacement && replacement !== link,'Stopped QR was reused')
    console.log('Stop sharing cleared the invitation and reissue generated a different one')
    return
  }
  if (await a.locator('#pair-advanced').evaluate(e=>e.open)) await a.locator('#pair-advanced summary').tap()
  const code = await a.locator('#pair-code').inputValue()
  assert(/^[0-9]{3}$/.test(code),'Missing short code')
  if (process.env.BLUEFIN_QA_CAPTURE) {
    // Paint opaque placeholders over secret pixels before exporting a QA image.
    await a.screenshot({path:join(process.env.BLUEFIN_QA_CAPTURE,'share-redacted.png'),mask:[a.locator('#pair-qr'),a.locator('#pair-code'),a.locator('#pair-long'),a.locator('#pair-link')],maskColor:'#8189a4'})
  }
  assert(await a.locator('#pair-code').isVisible() && !(await a.locator('#pair-long').isVisible()))
  await a.locator('#pair-code').tap()
  assert(await a.locator('#pair-code').evaluate(e=>e.selectionStart===0 && e.selectionEnd===e.value.length),'Code cannot be selected')
  if (clipboard) await a.evaluate(()=>navigator.clipboard.writeText('disposable-test'))
  else await a.evaluate(() => Object.defineProperty(navigator,'clipboard',{
    value:{async writeText(text) {globalThis.copyForTest=text}}
  }))
  const copy=async id=>{
    await a.locator('#pair-'+id).tap()
    if (clipboard) {
      await a.waitForFunction(async () => document.querySelector('#pair-note').textContent.includes('copied.'),null,{timeout:4000})
      return a.evaluate(()=>navigator.clipboard.readText())
    }
    await a.waitForFunction(()=>!!globalThis.copyForTest,null,{timeout:3000})
    return a.evaluate(()=>{const x=globalThis.copyForTest;delete globalThis.copyForTest;return x})
  }
  await a.locator('#pair-advanced summary').tap()
  assert(await copy('copy-code') === code, 'Copy short code differs')
  const handoff = await copy('copy')
  assert(handoff === link, 'Copy for Bluefin differs from decoded image')
  console.log('Selected and copied short code and full link')
  let copied
  if (manual) {
    copied = await copy('long-copy')
    assert(copied === initial.key, 'Displayed key did not match the invitation')
  }
  let buffer
  if (upload) {
    const download=a.waitForEvent('download',{timeout:5000})
    await a.locator('#pair-save').tap()
    const file=await download
    await a.locator('#pair-advanced summary').tap()
    await a.locator('#pair-body').evaluate(e=>{e.scrollTop=0})
    buffer=readFileSync(await file.path())
    await file.delete()
    const parsed=await reader.readBarcodes(new Uint8Array(buffer),{tryHarder:true})
    assert(parsed.some(r=>r.text===link),'Saved PNG has a different code')
    console.log('Saved image decoded and matched the on-screen invitation')
    if (photo) {
      // A phone photo exceeds the raw decoder's pixel budget, even as a
      // small JPEG. Include rotation and margins around the complete symbol.
      buffer=Buffer.from(await a.locator('#pair-qr').evaluate(img=>{
        const canvas=document.createElement('canvas')
        canvas.width=4032
        canvas.height=3024
        const ctx=canvas.getContext('2d')
        ctx.fillStyle='#243343'
        ctx.fillRect(0,0,4032,3024)
        ctx.translate(2016,1512)
        ctx.rotate(.065)
        ctx.drawImage(img,-980,-980,1960,1960)
        return canvas.toDataURL('image/jpeg',.95).split(',')[1]
      }),'base64')
    }
    if (process.argv.includes('--screenshot')) {
      // Pass the complete screen through the same local chooser, in memory.
      buffer = await a.screenshot()
      console.log('Importing a full 390 × 844 browser screenshot')
    }
  }
  if (textFile) {
    const download=a.waitForEvent('download',{timeout:5000})
    await a.locator('#pair-save-link').tap()
    const file=await download
    buffer=readFileSync(await file.path())
    await file.delete()
    assert(buffer.toString()===link,'Saved file differs from QR')
  }
  if (resume) await a.goto('about:blank')
  const b = await fresh(short || manual || upload || textFile || paste ? '' : link.slice(origin.length+1),nearby ? code : undefined)
  if (short || manual || upload || textFile || paste) {
    await b.touchscreen.tap(307,29)
    const entry=b.locator('#pair-entry')
    await entry.waitFor({timeout:6000})
    assert.equal(await entry.getAttribute('placeholder'),'000')
    await entry.tap()
    await b.keyboard.type('a!b-c--12_345')
    assert.equal(await entry.inputValue(),'ABC-123')
    await entry.fill('')
    await b.keyboard.type('00')
    await b.keyboard.press('Enter')
    await b.locator('#pair-message.problem').waitFor({timeout:3000})
    await entry.fill('')
    if (textFile) {
      await b.locator('#pair-image').setInputFiles({name:'invitation.txt',mimeType:'text/plain',buffer})
      await b.waitForFunction(()=>!!document.querySelector('#pair-entry').value)
      assert((await entry.inputValue())===code && !(await state(b)).pending,'File import needs explicit consent')
      await b.locator('#pair-submit').tap()
    } else if (upload) {
      const open=async bytes=>{
        const choosing=b.waitForEvent('filechooser',{timeout:4000})
        if (!await b.locator('#pair-other').evaluate(e=>e.open)) await b.locator('#pair-other summary').tap()
        await b.locator('#pair-import').tap()
        await (await choosing).setFiles({name:'qr.png', mimeType:'image/png', buffer:bytes})
      }
      await open(Buffer.from('invalid'))
      await b.waitForFunction(()=>document.querySelector('#pair-message')?.textContent.includes('No current'))
      if (photo) {
        assert.equal(await b.locator('#pair-photo').getAttribute('capture'),'environment')
        await b.locator('#pair-photo').setInputFiles({name:'photo.jpg',mimeType:'image/jpeg',buffer})
      } else await open(buffer)
      await b.locator('#pair-accept').waitFor({timeout:4500})
      assert(!(await state(b)).pending,'Import must not connect automatically')
      console.log('Invalid image rejected, valid file opened locally, explicit Connect required')
      await b.locator('#pair-accept').tap()
    } else {
      const value=short?code:manual?copied:handoff
      if (nearby) {
        await b.locator('#pair-other summary').tap()
        await b.locator('#pair-nearby').tap()
        await b.waitForFunction(()=>window.disconnected)
        assert((await entry.inputValue())===code && !(await state(b)).pending,'Discovery must not grant access')
        await b.locator('#pair-submit').tap()
      } else if (typing || manual) {
        await entry.tap()
        if (manual) {
          await b.evaluate(v => Object.defineProperty(navigator,'clipboard',{value:{async readText(){return v}}}),value)
          await b.locator('#pair-paste').tap()
        } else {
          await b.keyboard.type(value.replace('-','').toLowerCase(),{delay:36})
          assert.equal(await entry.inputValue(),value)
        }
        await b.locator('#pair-submit').tap()
      } else {
        if (clipboard) {
          await b.evaluate(v=>navigator.clipboard.writeText(v),value)
          console.log('Using Chromium headless clipboard APIs on both screens')
        } else await b.evaluate(v=>Object.defineProperty(navigator,'clipboard',{value:{async readText(){return v}}}),value)
        if (shortcut) {
          await entry.focus()
          await b.keyboard.press('Control+v')
        } else await b.locator('#pair-paste').tap()
        await b.waitForFunction(()=>!!document.querySelector('#pair-entry').value || !!document.querySelector('#pair-note').textContent,null,{timeout:3500})
        assert(!!(await entry.inputValue()),'Clipboard paste did not provide a value')
        assert(await entry.inputValue()===code,'Pasted invitation must display only its three-digit code')
        if (!short) assert(await b.locator('#pair-note').textContent().then(s=>s.includes('Private invitation')))
        await entry.focus()
        await b.locator('#pair-submit').tap()
      }
      console.log(nearby?'Read mock GATT':typing||manual?'Typed using keyboard':shortcut?'Pasted using keyboard':'Pasted using Paste',short?'short code':manual?'long code':'link')
      if(short) {
        const both=async()=>Promise.all([a,b].map(p=>p.locator('#pair-digits').innerText({timeout:32000})))
        await Promise.all([a,b].map(p=>p.locator('#pair-yes').waitFor({timeout:28000})))
        const pair=await both()
        assert(pair[0].length===9 && pair[0]===pair[1],'Screens did not match')
        console.log('Comparison matched on both devices')
        if (process.argv.includes('--decline')) {
          await a.locator('#pair-no').tap()
          await b.locator('#pair-yes').tap()
          await b.locator('#pair-message.problem').waitFor({timeout:35000})
          for(const p of [a,b]) assert.equal((await state(p)).paired,0)
          console.log('Declining on one side prevented pairing')
          return
        }
        await b.locator('#pair-yes').tap()
        await wait(700)
        assert.equal((await state(a)).paired,0,'One-sided match should never pair')
        await a.locator('#pair-yes').tap()
      }
    }
  } else {
    assert(await b.evaluate(()=>window.bluefinJoinOnUnlock === true))
    assert(await b.locator('#pair-accept').isHidden(),'Passkey and Connect should not require another tap')
  }
  if (resume) {
    await wait(3500)
    const saved = await Promise.race([state(b), wait(1500).then(()=>null)])
    assert(saved?.pending && !saved.paired && !saved.libraries, 'Cannot read the saved request while issuer is closed')
    console.log('Pending request readable while issuer is closed')
    await b.locator('#pair-refresh').tap()
    await b.waitForFunction(()=>document.querySelector('#pair-check-result').textContent.length>0,null,{timeout:3000})
    if (process.argv.includes('--cancel-saved')) {
      await b.locator('#pair-clear').tap()
      await b.locator('#pair-show').waitFor({timeout:7000})
      assert(!(await state(b)).pending)
      console.log('Check connection acknowledged, saved lookup cancelled')
      return
    }
    if (restartRecipient) {
      await b.goto('about:blank')
      // Keep the recipient's real encrypted vault through a web release.
      if (!live && process.env.BLUEFIN_UPGRADE_SITE) site = resolve(process.env.BLUEFIN_UPGRADE_SITE)
      await b.goto(origin+'/')
      await unlock(b)
      assert.equal(await b.locator('#gate').count(), 0, 'First pending link blocked Home while the issuer was closed')
      const restored = await state(b)
      assert(restored.pending && !restored.paired, 'Receiver lost the saved code on restart')
      console.log('Recipient recovered the request at Home without re-entering it')
    }
    if (replaceSaved) {
      const openPending = async (fromSettings = false) => {
        // The X returns to Settings. Its first row reopens Connect.
        if (fromSettings) await b.touchscreen.tap(114,104)
        else await b.touchscreen.tap(307,29)
        await b.locator('#pair-refresh').waitFor({timeout:7000})
        await b.locator('#pair-clear').waitFor({timeout:3500})
      }
      await openPending()
      await b.locator('#pair-close').tap()
      await b.locator('#connect-dialog').waitFor({state:'hidden',timeout:3000})
      assert((await state(b)).pending, 'Close must not discard an invitation')
      await openPending(true)
      await b.locator('#pair-refresh').tap()
      const start = Date.now()
      await b.locator('#pair-clear').tap()
      await b.locator('#pair-entry').waitFor({timeout:5000})
      assert(!(await state(b)).pending && !(await b.locator('#pair-entry').inputValue()))
      console.log('Cancelled the restored attempt during a connection check in',Date.now()-start,'ms')
      await b.reload()
      await unlock(b)
      assert(!(await state(b)).pending, 'Cancelled request returned on reload')
      const c = await fresh()
      await c.touchscreen.tap(307,29)
      await c.locator('#pair-show').tap()
      await c.locator('#pair-qr[src]').waitFor({state:'attached',timeout:5000})
      const nextLink = await c.locator('#pair-link').inputValue()
      assert(nextLink && nextLink !== link)
      await b.touchscreen.tap(307,29)
      await b.evaluate(value=>navigator.clipboard.writeText(value),nextLink)
      await b.locator('#pair-paste').tap()
      await b.waitForFunction(()=>document.querySelector('#pair-entry').value.length === 3)
      await b.locator('#pair-submit').tap()
      for (const p of [b,c]) {
        await p.locator('#pair-done').waitFor({timeout:35000})
        const linked = await state(p)
        assert(linked.paired === 1 && !linked.pending && !linked.issuing)
      }
      assert.equal(failures,0)
      console.log('Cancelled request stayed gone. A different invitation paired both profiles.')
      return
    }
    await a.goto(origin+'/')
    await unlock(a)
    console.log('Reopened the issuing profile to Home without revisiting Connect')
  }
  for(let i=0;i<60;i++) {
    await wait(650)
    const rows = await Promise.all([state(a),state(b)]).catch(()=>[])
    if (rows.length===2 && rows.every(r=>r.paired===1 && !r.pending && !r.issuing && !r.libraries)) {
      assert.equal(failures,0)
      for (const page of (restartRecipient ? [] : resume ? [b] : [a,b])) {
        await page.locator('#pair-done').waitFor({timeout:5500})
        assert.equal(await page.locator('#pair-message').innerText(),'Device linked.')
        if (process.env.BLUEFIN_QA_CAPTURE && page === b) await page.screenshot({path:join(process.env.BLUEFIN_QA_CAPTURE,'linked.png')})
        await page.locator('#pair-done').tap()
        await page.locator('#connect-dialog').waitFor({state:'hidden'})
      }
      if (!restartRecipient) console.log('Link confirmation and Done verified')
      if (process.argv.includes('--manage')) {
        await b.reload()
        await unlock(b)
        await b.touchscreen.tap(307,29)
        const list=b.locator('#pair-devices')
        await list.locator('article').waitFor({timeout:10000})
        assert.equal(await list.locator('article').count(),1)
        assert(!(await list.innerText()).match(/[0-9a-f]{32}/i),'Private endpoint exposed')
        assert((await list.innerText()).includes('No libraries'))
        const remove=list.getByRole('button',{name:'Remove device'})
        await remove.tap()
        await list.getByRole('button',{name:'Cancel'}).tap()
        assert.equal((await state(b)).paired,1)
        await remove.tap()
        await list.getByRole('button',{name:'Confirm removal'}).tap()
        await list.locator('article').waitFor({state:'detached',timeout:10000})
        await b.reload()
        await unlock(b)
        assert.equal((await state(b)).paired,0)
        console.log('Device restored, cancellation preserved it, confirmed removal survived reload')
      }
      console.log(short?'Short code':manual?'Manual code':paste?'Pasted link':upload?'Imported QR':'QR', 'linked two standalone devices, no library before or after')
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
