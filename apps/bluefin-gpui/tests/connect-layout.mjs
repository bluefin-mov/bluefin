// Exercise the browser-owned Connect form without starting pairing or contacting a peer.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { browserRelayUrl, adaptRelaySockets } from '../site/relay-socket.mjs'
const relayPolicy = JSON.parse(readFileSync(new URL('../../bluefin-universal/mesh-policy.json',import.meta.url)))
const relayHosts = new Set(relayPolicy.relays.map(relay=>new URL(relay).hostname))
for (const region of ['use1-1','usw1-1']) {
  const host = region+'.relay.n0.iroh.link'
  assert.equal(browserRelayUrl('https://'+host+'./ping',relayHosts),'https://'+host+'/ping')
  assert.equal(browserRelayUrl('https://'+host+'./relay',relayHosts),'https://'+host+'./relay')
  for (const suffix of ['/relay',':443/relay?test=1']) {
    assert.equal(browserRelayUrl('wss://'+host+'.'+suffix,relayHosts), 'wss://'+host+suffix)
  }
}
for (const url of ['wss://example.org./relay','wss://example.org./other','wss://example.org/relay','https://example.org./relay','ws://example.org./relay']) {
  assert.equal(browserRelayUrl(url,relayHosts), url)
}
assert.throws(()=>adaptRelaySockets('no matching socket',relayPolicy))
const engines = createRequire(import.meta.url)('playwright')
const origin = 'https://bluefin.mov'
const resources = {
  '/': ['text/html', '<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><link rel="stylesheet" href="/style.css"><div id="arrival" hidden><svg class="fin"></svg></div><canvas></canvas>'],
  '/style.css': ['text/css',readFileSync(new URL('../site/style.css',import.meta.url))],
  '/connect.js': ['text/javascript',readFileSync(new URL('../site/connect.js',import.meta.url))]
}
const browser = await engines[process.argv[2] || 'chromium'].launch()
try {
  const page = await browser.newPage({isMobile:true,hasTouch:true,colorScheme:'dark',reducedMotion:'reduce'})
  await page.route('**/*', route => {
    const url = new URL(route.request().url())
    const resource = url.origin === origin && resources[url.pathname]
    return resource ? route.fulfill({contentType:resource[0],body:resource[1]}) : route.abort()
  })
  await page.goto(origin)
  await page.evaluate(async () => {
    window.ui = await import('/connect.js')
    window.claims = []
    window.actions = []
    window.sample = 'https://bluefin.mov/#bluefin-connect=MC1-TEST'
    ui.installConnect((action, value) => {
      actions.push([action,value])
      if (action === 'close') ui.closeConnect()
      if (action === 'claim') claims.push(value)
      if (action === 'clear') window.cleared = (window.cleared || 0) + 1
    }, input => input === sample ? 'ABC123' : '')
    window.update = data => ui.updateConnect(JSON.stringify({libraries:[],peers:0,...data}))
  })
  await page.evaluate(() => update({}))
  await page.locator('#pair-purpose').tap()
  assert(await page.locator('#pair-need-library').isVisible())
  assert(await page.locator('#pair-viewer').isHidden())
  // Sharing is primary when authorized. Only the reviewed folder may be sent.
  await page.evaluate(()=>update({libraries:['Home'], shareable:[0]}))
  const purpose = page.locator('#pair-purpose')
  const personal = page.locator('#pair-personal')
  assert.equal(await purpose.innerText(),'Another person')
  assert.equal(await personal.innerText(),'My device')
  const scope = await page.locator('#pair-resources').innerText()
  for (const resource of ['Share access','Movie libraries','Music libraries','Computers','Private files','Remote requires separate approval']) {
    assert(scope.includes(resource), resource)
  }
  assert.equal(await page.evaluate(()=>actions.length),0)
  await page.locator('#pair-viewer button').tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['viewer',0])
  await page.evaluate(()=>update({libraries:['Home'],shareable:[0],viewer:{id:7,library:0,folders:['TV','Music']}}))
  assert(await page.locator('#pair-show').isDisabled())
  assert(await personal.isHidden())
  assert.equal(await page.locator('#pair-create').innerText(),'Create library link')
  await page.selectOption('#pair-folder','1')
  await page.locator('#pair-show').tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['showViewer','[7,1,1800]'])
  await page.evaluate(()=>update({libraries:['Home'],shareable:[0],viewer:{id:8,library:0,folders:['TV']}}))
  assert.equal(await page.locator('#pair-folder').inputValue(),'0')
  await page.locator('#pair-show').tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['showViewer','[8,0,1800]'])
  await page.locator('#pair-viewer button').tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['viewer',null])
  await page.evaluate(()=>update({libraries:['Home'],shareable:[0]}))
  assert(await personal.isVisible())
  assert.equal(await page.locator('#pair-create').innerText(),'Link device only')
  await page.locator('#pair-show').tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['show',1800])
  for (const profile of [{temporary:true},{restricted:true}]) {
    await page.evaluate(profile=>{
      ui.closeConnect()
      window.bluefinConnectStorage = profile
      update({libraries:['Home'],shareable:[0]})
    },profile)
    assert(await page.locator('#pair-viewer').isHidden())
    assert(await purpose.isHidden())
    assert(await personal.isVisible())
    assert(await page.locator('#pair-show').isEnabled())
  }
  await page.evaluate(()=>{ ui.closeConnect(); delete window.bluefinConnectStorage; update({}) })
  assert(await page.locator('#pair-viewer').isHidden())
  await page.evaluate(()=>{ actions.length = 0 })
  // Test WebKit touch dispatch independently of the system paste permission.
  const entry = page.locator('#pair-entry')
  const paste = (value) => page.evaluate(value => {
    const event = new Event('paste',{bubbles:true,cancelable:true})
    Object.defineProperty(event,'clipboardData',{value:{files:[],getData:()=>value ?? sample}})
    document.querySelector('#pair-entry').dispatchEvent(event)
  },value)
  // A full invitation without a device locator goes to Rust for review only.
  await paste('MC1-TEST2')
  assert.equal(await entry.inputValue(),'')
  assert.deepEqual(await page.evaluate(()=>actions),[['review','MC1-TEST2']])
  const accept = page.locator('#pair-accept')
  await page.evaluate(()=>update({received:'passkeyRequired'}))
  assert(await accept.isHidden())
  await page.locator('#pair-title').press('Enter')
  assert.equal(await page.evaluate(()=>actions.length),1)
  await page.evaluate(()=>update({received:'account'}))
  assert.equal(await accept.innerText(),'Enroll this browser')
  assert(await page.locator('#pair-show').isHidden())
  await page.locator('#pair-title').press('Enter')
  assert.equal(await page.evaluate(()=>actions.length),1)
  await accept.tap()
  assert.deepEqual(await page.evaluate(()=>actions.map(([kind])=>kind)),['review','acceptAccount'])
  await page.evaluate(()=>update({received:'device'}))
  assert.equal(await accept.innerText(),'Link device')
  await accept.tap()
  assert.deepEqual(await page.evaluate(()=>actions.map(([kind])=>kind)),['review','acceptAccount','claim'])
  await page.evaluate(()=>{ actions.length = claims.length = 0; update({}) })
  // A comparison is valid only while its original page stays visible.
  for (const issuer of [false,true]) {
    await page.evaluate(issuer=>{
      if (issuer) ui.showInvitation('003',sample,1,new Uint8Array(3),Date.now()+60000,'')
      window.response = ui.confirmMatch('ABCD 0123',issuer)
    },issuer)
    assert.equal(await page.evaluate(()=>ui.confirmMatch('ZZZZ 2222',false)),false)
    assert.equal(await page.locator('#pair-digits').innerText(),'ABCD 0123')
    await page.evaluate(()=>{
      Object.defineProperty(document,'hidden',{configurable:true,value:true})
      document.dispatchEvent(new Event('visibilitychange'))
      delete document.hidden
    })
    assert(await page.locator('#pair-match').isHidden())
    assert.equal(await page.evaluate(()=>response),false)
    await page.evaluate(()=>ui.clearInvitation())
  }
  await page.evaluate(()=>{
    ui.showInvitation('003',sample,1,new Uint8Array(3),Date.now()+60000,'')
    window.response = ui.confirmMatch('ABCD 0123',true)
    ui.showInvitation('003',sample,1,new Uint8Array(3),Date.now()+60000,'')
  })
  await page.tap('#pair-yes')
  assert.equal(await page.evaluate(()=>response),false)
  await page.evaluate(()=>ui.clearInvitation())
  await entry.fill('003')
  assert.equal(await page.evaluate(()=>actions.length),0)
  await page.tap('#pair-submit')
  assert.deepEqual(await page.evaluate(()=>actions),[['claim','003']])
  await page.evaluate(()=>{ actions.length = claims.length = 0; update({}) })
  await entry.focus()
  await paste()
  assert.equal(await entry.inputValue(),'ABC-123')
  assert.equal(await page.evaluate(()=>claims.length),0)
  await page.tap('#pair-submit')
  await page.waitForTimeout(350)
  assert(await page.evaluate(()=>claims.length===1 && claims[0]===sample))
  await page.evaluate(() => update({}))
  await entry.focus()
  await paste()
  await entry.press('End')
  await entry.press('Backspace')
  await page.keyboard.type('3')
  assert.equal(await entry.inputValue(),'ABC-123')
  await page.tap('#pair-submit')
  assert(await page.evaluate(()=>claims.length===2 && claims[1]==='ABC-123'))
  await page.tap('#pair-close')
  await page.evaluate(() => update({}))
  assert.equal(await entry.inputValue(),'')
  console.log('One touch submits a pasted invitation. Edits discard its private payload.')
  // A mobile keyboard may commit its last composition without another input.
  const compose = () => entry.evaluate(field => {
    field.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}))
    field.value = 'abc123'
    field.dispatchEvent(new InputEvent('input',{inputType:'insertCompositionText',data:field.value,
      bubbles:true,isComposing:true}))
    field.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true,data:field.value}))
  })
  await entry.focus()
  await compose()
  assert.equal(await entry.inputValue(),'ABC-123')
  assert(await page.locator('#pair-submit').isEnabled())
  await paste()
  await compose()
  await page.tap('#pair-submit')
  assert(await page.evaluate(()=>claims.length===3 && claims[2]==='ABC-123'))
  await page.tap('#pair-close')
  await page.evaluate(() => update({}))
  console.log('A mobile keyboard can commit a code and replace a pasted private invitation.')
  await page.evaluate(() => update({pending:true,canCancel:true,phase:'No reply yet.'}))
  await page.tap('#pair-refresh')
  await page.tap('#pair-clear')
  assert.equal(await page.evaluate(()=>window.cleared),1)
  await page.evaluate(() => update({}))
  assert.equal(await entry.inputValue(),'')
  assert.equal(await page.locator('#pair-check-result').textContent(),'')
  await page.evaluate(() => update({pending:true,canCancel:false,phase:'Saving confirmation…'}))
  assert(await page.locator('#pair-clear').isHidden())
  await page.tap('#pair-close')
  assert(await page.locator('#connect-dialog').isHidden())
  await page.evaluate(() => update({}))
  console.log('A waiting request can be cancelled during Check. Closing preserves a confirmation.')
  await page.setViewportSize({width:360,height:640})
  await page.evaluate(() => {
    const peer = (label,key) => ({label,outgoing:[],incoming:[],access:[{key,label:'Original library',grant:true}]})
    window.existing = {peers:1,devices:[peer('First','one')],libraries:['Original library']}
    update(existing)
  })
  const devices = page.locator('#pair-devices')
  // The owner already has a library. That says nothing about the recipient.
  const actionCount = await page.evaluate(() => {
    ui.showInvitation('ABC123',sample,1,new Uint8Array(3),Date.now()+86400000,'')
    window.inviting = {...existing,issuing:true,message:'Library access saved. Sharing with other devices in the background.'}
    update(inviting)
    return actions.length
  })
  const inspect = page.locator('#pair-inspect')
  assert.match(await page.locator('#pair-message').innerText(),/^Invitation open/)
  assert.equal(await inspect.innerText(),'View linked devices (1)')
  await inspect.tap()
  assert(await page.locator('#pair-share').isHidden())
  assert(await page.locator('#pair-stop').isHidden())
  assert.match(await devices.innerText(),/You share · No libraries/)
  assert.equal(await devices.locator('button').count(),0)
  await page.evaluate(()=>update({...inviting,recent:1}))
  assert.equal(await inspect.getAttribute('aria-expanded'),'true')
  await inspect.tap()
  assert(await page.locator('#pair-share').isVisible())
  assert.equal(await page.locator('#pair-code').inputValue(),'ABC-123')
  assert.equal(await page.locator('#pair-copy-code').textContent(),'Copy code')
  assert(await page.locator('#pair-advanced').evaluate(el=>!el.open))
  assert(await page.locator('#pair-system').isVisible())
  assert.equal(await page.locator('#pair-copy').textContent(),'Copy private link')
  assert(await page.locator('#pair-save').isHidden())
  assert(await page.locator('#pair-code').evaluate(e=>e.scrollWidth<=e.clientWidth))
  assert.equal(await page.evaluate(()=>actions.length),actionCount)
  await inspect.tap()
  await page.evaluate(()=>{ui.clearInvitation();update(existing)})
  assert(await inspect.isHidden())
  console.log('Saved links are visible without cancelling or exposing the open invitation.')
  await devices.getByRole('button',{name:'Share Original library'}).tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['choose','one'])
  await page.evaluate(() => {
    window.choices = {id:17,key:'one',folders:['Cinema','Albums'],allowFriend:true}
    update({...existing,share:{key:'one',loading:true}})
    update({...existing,share:choices})
  })
  const confirm = devices.getByRole('button',{name:'Confirm sharing'})
  assert(await confirm.isDisabled())
  await devices.getByLabel('Library',{exact:true}).selectOption({label:'Albums'})
  assert(await confirm.isEnabled())
  const mode = devices.getByLabel('Access',{exact:true})
  await mode.selectOption('read')
  // A routine peer update must not silently widen the selected role back
  // to Friend, discard the selected folder or revive a detached form.
  const grants = () => page.evaluate(()=>actions.filter(([kind])=>kind==='grant').length)
  const before = await grants()
  await confirm.evaluate(b=>{window.oldConfirm=b})
  await page.evaluate(()=>{
    update({...existing,share:choices,devices:[{...existing.devices[0],files:1}]})
  })
  assert.equal(await mode.inputValue(),'read')
  assert.equal(await devices.getByLabel('Library',{exact:true}).inputValue(),'1')
  await page.evaluate(()=>window.oldConfirm.click())
  assert.equal(await grants(),before)
  await mode.selectOption('friend')
  assert((await devices.innerText()).includes('owner can see requests'))
  await confirm.tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['grant','["one",1,true,17]'])
  // The most common single-library case stays read-only through a
  // status refresh and submits only once for the current review.
  await page.evaluate(()=>update({...existing,share:{...choices,id:20,folders:['Cinema']}}))
  await mode.selectOption('read')
  await page.evaluate(()=>update({...existing,share:{...choices,id:20,folders:['Cinema']},
    devices:[{...existing.devices[0],files:2}]}))
  assert.equal(await mode.inputValue(),'read')
  await confirm.tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['grant','["one",0,false,20]'])
  assert(await confirm.isDisabled())
  // A new review starts with no old collection selection.
  await page.evaluate(()=>update({...existing,share:{...choices,id:18}}))
  assert(await confirm.isDisabled())
  await page.evaluate(()=>update({...existing,share:{...choices,id:19,allowFriend:false,folders:['Albums']}}))
  assert.equal(await devices.getByLabel('Access',{exact:true}).locator('option').count(),1)
  assert.equal(await devices.getByLabel('Access',{exact:true}).inputValue(),'read')
  await confirm.tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['grant','["one",0,false,19]'])
  await page.evaluate(()=>update({...existing,message:'Confirm request on the trusted host'}))
  assert.match(await page.locator('#pair-message').innerText(),/Confirm request/)
  await page.evaluate(()=>{
    update({...existing,issuing:true})
    update({...existing,peers:2,devices:[...existing.devices,{label:'Second',outgoing:[],incoming:[],access:[]}]})
  })
  assert.match(await devices.locator('strong').first().innerText(),/Second · Just linked/)
  await page.evaluate(()=>update({...existing,peers:2,devices:[...existing.devices,
    {label:'Second',outgoing:[],incoming:[],access:[{key:'two',label:'Original library',grant:true}]}]}))
  assert.equal(await page.locator('#pair-done').innerText(),'Finish without sharing')
  assert(await devices.evaluate(list=>list.getBoundingClientRect().top < document.querySelector('#pair-done').getBoundingClientRect().top))
  assert.match(await page.locator('#pair-linked-info').innerText(),/Choose Share/)
  await devices.locator('article').first().getByRole('button',{name:'Share Original library'}).tap()
  assert.deepEqual(await page.evaluate(()=>actions.at(-1)),['choose','two'])
  await page.evaluate(()=>update({...existing,peers:2,devices:[...existing.devices,
    {label:'Second',outgoing:['Library (Friend · approved)'],incoming:[],access:[]}]}))
  assert.match(await page.locator('#pair-linked-info').innerText(),/Library access approved/)
  await page.tap('#pair-close')
  await page.evaluate(()=>update({}))
  console.log('Existing links, folder selection, friend and read-only roles, and new recipient order passed.')
  for (const colorScheme of ['light','dark']) {
    await page.emulateMedia({colorScheme})
    for (const opaque of [true,false]) {
      const palette = await page.evaluate(opaque => {
        document.body.toggleAttribute('data-opaque',opaque)
        const dialog = document.querySelector('#connect-dialog')
        const style = getComputedStyle(dialog)
        const backdrop = getComputedStyle(dialog,'::backdrop')
        return {
          tile:getComputedStyle(document.body).backgroundImage,
          paper:getComputedStyle(document.documentElement).backgroundColor,
          colors:[style.color,getComputedStyle(document.querySelector('#pair-show')).color],
          ink:getComputedStyle(document.documentElement).color,
          surface:style.backgroundColor,
          shade:backdrop.backgroundColor,
          filter:style.backdropFilter || style.webkitBackdropFilter
        }
      },opaque)
      assert(palette.tile.includes(colorScheme === 'dark' ? 'navy.png' : 'silver.png'))
      assert.equal(palette.paper,colorScheme === 'dark' ? 'rgb(7, 24, 40)' : 'rgb(193, 201, 208)')
      assert.deepEqual(palette.colors,[palette.ink,palette.ink])
      assert.equal(palette.surface,'rgba(0, 0, 0, 0)')
      assert.equal(palette.shade,'rgba(0, 0, 0, 0)')
      assert.equal(palette.filter,'none')
    }
  }
  // Safari can retain a keyboard-sized visual viewport after a canvas input.
  await page.evaluate(() => {
    const dialog = document.querySelector('#connect-dialog')
    dialog.style.setProperty('--pair-height','260px')
    dialog.style.setProperty('--pair-offset','40px')
  })
  const connect = page.getByRole('button',{name:'Connect',exact:true})
  await entry.fill('')
  assert(await connect.isVisible() && await connect.isDisabled())
  const previous = await page.evaluate(()=>claims.length)
  for (const how of ['tap','Enter']) {
    await entry.fill('')
    await entry.pressSequentially('a2b3c4')
    assert.equal(await entry.inputValue(),'A2B-3C4')
    if (how==='tap') await connect.tap()
    else await entry.press('Enter')
    await page.evaluate(()=>update({}))
  }
  assert.deepEqual(await page.evaluate(n=>claims.slice(n),previous),['A2B-3C4','A2B-3C4'])
  await entry.fill('')
  await entry.blur()
  const panelHeight = () => page.locator('#connect-dialog').evaluate(el => el.offsetHeight)
  assert(await panelHeight() > 300)
  await page.locator('#pair-entry').focus()
  assert(await panelHeight() <= 260)
  await page.locator('#pair-entry').blur()
  assert(await panelHeight() > 300)
  await page.tap('#pair-close')
  for (const [width,height] of [[320,480],[375,667],[390,720],[844,390],[932,430],[768,1024],[1366,768]]) {
    await page.setViewportSize({width,height})
    await page.evaluate(() => update({message:'Connection recovery will retry automatically.'}))
    const check = async () => {
      await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))))
      const result = await page.evaluate(() => {
        const box = document.querySelector('#connect-dialog')
        const rect = box.getBoundingClientRect()
        const body = document.querySelector('#pair-body')
        const close = document.querySelector('#pair-close').getBoundingClientRect()
        const paste = document.querySelector('#pair-paste')
        const expiry = document.querySelector('#pair-expiry')
        const view = window.visualViewport
        return [
          rect.top >= view.offsetTop - 1 && rect.bottom <= view.offsetTop + view.height + 1,
          rect.left >= -1 && rect.right <= view.width + 1,
          body.scrollWidth <= body.clientWidth + 1,
          !paste.offsetHeight || paste.offsetHeight <= 52,
          !expiry.offsetHeight || expiry.offsetHeight >= 44,
          close.top >= rect.top && close.bottom <= rect.bottom,
          body.clientHeight > 0 && getComputedStyle(document.querySelector('canvas')).visibility === 'hidden'
        ]
      })
      assert(result.every(Boolean), width+'×'+height+' '+JSON.stringify(result))
    }
    await check()
    await page.locator('#pair-duration summary').tap()
    await page.selectOption('#pair-expiry','custom')
    await page.fill('#pair-entry','ABC-123')
    await page.setViewportSize({width,height:Math.min(height,260)})
    await check()
    const box = await page.locator('#pair-body').boundingBox()
    const field = await page.locator('#pair-entry').boundingBox()
    const button = await connect.boundingBox()
    assert(button.x >= field.x + field.width && button.x + button.width <= width)
    assert(Math.abs(button.y-field.y)<4 && button.height >= 44)
    assert(field.y >= box.y-1 && field.y + field.height <= box.y + box.height + 1)
    await page.setViewportSize({width,height})
    await page.evaluate(() => {
      document.activeElement.blur()
      update({libraries:Array.from({length:12}, (_,i) => 'Library '+i)})
      document.querySelector('#pair-body').scrollTop = 9999
    })
    await check()
    assert(await page.evaluate(() => {
      const body = document.querySelector('#pair-body')
      const before = body.scrollTop
      update({libraries:Array.from({length:12}, (_,i) => 'Library '+i)})
      return before > 0 && body.scrollTop === before &&
        body.getBoundingClientRect().bottom >= body.querySelector('#pair-libraries button:last-child').getBoundingClientRect().bottom
    }))
    await page.evaluate(() => update({received:'device'}))
    assert.equal(await page.locator('#pair-body').evaluate(el=>el.scrollTop),0)
    await page.tap('#pair-close')
    assert(await page.locator('canvas').isVisible())
    console.log(width+'×'+height+' Connect controls, keyboard space and scrolling passed')
  }
} finally { await browser.close() }
