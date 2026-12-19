// Opt-in integration. A real Chromium WebAuthn authenticator, no accounts or DNS.
// Usage: node tests/static-browser.mjs <static-site build directory>
import { strict as assert } from 'node:assert'
import { createRequire } from 'node:module'
import { homeRead, observeUnlock } from './home-catalog.mjs'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
const root = resolve(process.argv[2])
const rules = readFileSync(join(root,'_headers'),'utf8').split('\n')
// A missing URL uses the fallback document. Rules limited to / and
// /index.html still allow the host to rewrite that response.
assert.equal(rules[0], '/*')
const headers = {}
for (const rule of rules.slice(1)) {
  if (!rule.startsWith('  ')) break
  const key = rule.indexOf(':')
  headers[rule.slice(2,key)] = rule.slice(key+1).trim()
}
assert.match(headers['Cache-Control'], /\bno-transform\b/)
assert.match(headers['Content-Security-Policy'], /script-src 'self' 'wasm-unsafe-eval';/)
const origin = 'https://bluefin.mov'
const mime = { '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json', '.svg': 'image/svg+xml', '.js': 'text/javascript', '.html': 'text/html', '.css': 'text/css', '.png': 'image/png', '.json': 'application/json' }
const browser = await chromium.launch({ args: [
  '--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader','--enable-webgl',
  '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface'
] })
try {
  const ctx = await browser.newContext({ serviceWorkers: 'block', viewport: {width: 390,height: 844}, deviceScaleFactor: 3, isMobile: true, hasTouch: true })
  const page = await ctx.newPage()
  const beforeUnlock = await observeUnlock(page)
  const cdp = await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true,
    hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true, hasHmacSecret: true
  } })
  const invalid = [], received = [], external = new Set(), errors = [], topics = new Set()
  await ctx.route('**/*', async route => {
    const request = route.request()
    const url = new URL(request.url())
    if (url.origin !== origin) {
      const kind = await homeRead(request)
      if (kind) topics.add(kind)
      else external.add(url.hostname)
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
    const checkGate = async () => {
      await page.emulateMedia({colorScheme:'dark',reducedMotion:'reduce'})
      assert.equal(await page.locator('.signature path').first().evaluate(p => getComputedStyle(p).fill),
        'rgb(162, 172, 176)', 'The fin stays silver on both create and unlock screens')
      await page.waitForFunction(() => getComputedStyle(document.querySelector('.identity'),'::after').animationName === 'none')
      await page.evaluate(() => document.fonts.ready)
      for (const [width,height] of [[320,490],[390,844],[462,822],[844,350],[1200,820]]) {
        await page.setViewportSize({width,height})
        const ok = await page.evaluate(() => {
          const gate = document.querySelector('#gate')
          const logo = document.querySelector('.signature').getBoundingClientRect()
          const nav = document.querySelector('nav').getBoundingClientRect()
          const mid = Math.abs(logo.top+nav.bottom-gate.clientHeight)
          return gate.scrollWidth <= gate.clientWidth && (mid < 3 || gate.scrollHeight > gate.clientHeight)
            && Math.abs(logo.left+logo.right-gate.clientWidth) < 2
        })
        assert(ok, 'Misaligned passkey screen at '+width+'×'+height)
      }
      await page.setViewportSize({width:390,height:844})
      await page.emulateMedia({reducedMotion:'no-preference'})
      assert.equal(await page.locator('#title').textContent(), 'bluefin')
      assert.equal(await page.locator('.identity').evaluate(el => getComputedStyle(el, '::after').backgroundImage), 'none')
    }
    await checkGate()
    assert.match(await page.locator('link[rel="icon"][type="image/svg+xml"]').first().getAttribute('href'),/favicon\.svg$/)
    const manifest = await page.evaluate(async () => (await fetch(document.querySelector('link[rel=manifest]').href)).json())
    assert.equal(manifest.display,'standalone')
    assert(manifest.icons.some(icon=>icon.type==='image/svg+xml'))
    for (const scheme of ['dark','light']) {
      await page.emulateMedia({colorScheme:scheme})
      await page.waitForFunction(s=>document.querySelector('link[rel="apple-touch-icon"]').href.endsWith('bluefin-'+s+'.png'),scheme)
    }
    await page.locator('#install').click()
    assert(await page.locator('#install-guide').isVisible())
    await page.keyboard.press('Escape')
    await page.evaluate(() => {
      const offer=new Event('beforeinstallprompt',{cancelable:true})
      offer.prompt=async()=>{window.prompted=true}
      window.dispatchEvent(offer)
    })
    await page.locator('#install').click()
    await page.locator('#use-prompt').click()
    assert(await page.evaluate(()=>window.prompted))
    await page.keyboard.press('Escape')
    await page.keyboard.press('Tab')
    assert(await page.locator('#about:focus-visible').count())
    assert.equal(await page.locator('#about').evaluate(el=>getComputedStyle(el).textDecorationLine),'underline')
    await page.locator('#about').click()
    assert(await page.locator('#privacy').isVisible())
    await page.keyboard.press('Escape')
    const file = process.env.BLUEFIN_TEST_WEBM
    const localPlayback = async (trigger) => {
      const choice = page.waitForEvent('filechooser', {timeout:5000})
      await trigger()
      await (await choice).setFiles(file)
      await page.waitForTimeout(1200)
      await capture('files-in-app')
      await page.touchscreen.tap(74,360)
      const clip = page.locator('video[src^="blob:"]').first()
      await page.waitForFunction(() => [...document.querySelectorAll('video')].some(v =>
        v.src.startsWith('blob:') && v.videoWidth && v.currentTime > 0.1))
      await page.waitForSelector('#bf-room[data-ready]', {timeout:45000})
      const decoder = await clip.elementHandle()
      // A short fixture may have ended while the room initialized on a
      // software renderer. PiP intentionally rejects finished media.
      await decoder.evaluate(v => {
        v.pause()
        if (v.ended) v.currentTime = 0.1
      })
      await page.waitForFunction(v => !v.ended && !v.seeking && v.readyState >= 2, decoder)
      // Simulate a host ignoring the opt-out on app switch, then an
      // intentional PiP request on the same, genuinely decoded video.
      const pip = await decoder.evaluate(v => {
        const disabled = () => v.hasAttribute('disablepictureinpicture')
        const result = [disabled()]
        let mode = 'picture-in-picture'
        Object.defineProperties(v,{
          webkitPresentationMode:{configurable:true,get:()=>mode},
          webkitSetPresentationMode:{configurable:true,value:next=>{mode=next}},
          requestPictureInPicture:{configurable:true,value:async()=>{
            result.push(disabled())
            v.dispatchEvent(new Event('enterpictureinpicture'))
          }}
        })
        v.dispatchEvent(new Event('webkitpresentationmodechanged'))
        result.push(mode)
        document.querySelector('#bf-room [data-key=pip]').click()
        result.push(disabled())
        v.dispatchEvent(new Event('leavepictureinpicture'))
        result.push(disabled())
        delete v.webkitPresentationMode
        delete v.webkitSetPresentationMode
        delete v.requestPictureInPicture
        return result
      })
      assert.deepEqual(pip,[true,'inline',false,false,true])
      await page.locator('#bf-room [data-key=collapse]').evaluate(el => el.click())
      await page.waitForFunction(v => !document.querySelector('#bf-room') &&
        v.isConnected && v.getBoundingClientRect().width === 80, decoder, {timeout:45000})
      const position = await decoder.boundingBox()
      assert(Math.abs(position.x - 18) <= 1 && Math.abs(position.y - 706) <= 1)
      await page.mouse.move(145,380)
      await page.mouse.wheel(0,350)
      await page.waitForTimeout(650)
      await capture('docked-scroll')
      assert.deepEqual(await decoder.boundingBox(), position)
      // If docking switches off the edge-to-edge scroller, the top tools
      // disappear with the hero and this tap misses the file chooser.
      const [picker] = await Promise.all([page.waitForEvent('filechooser'),trigger()])
      await picker.setFiles([])
      assert(await decoder.evaluate(v => v.isConnected && v.paused))
      assert(!JSON.stringify(await ctx.storageState()).includes(file.split('/').pop().split('.')[0]))
      await page.touchscreen.tap(350,728)
      await page.waitForFunction(() => !document.querySelector('video[src^="blob:"]'))
      await page.mouse.wheel(0,-400)
      await page.waitForTimeout(450)
    }
    // Recovery can select encrypted files before unlock. A media file
    // chooser must never be reachable from the locked profile.
    assert.equal(await page.locator('input[type=file]:not(#backup-file), #open-file').count(), 0)
    assert.equal(await page.locator('#backup-file[hidden]').count(), 1)
    assert.equal(await page.locator('#backup-file').getAttribute('accept'), '.bluefin,application/octet-stream')
    assert(await page.isVisible('#restore'))
    await page.locator('#backup-file').setInputFiles({
      name:'invalid.bluefin',mimeType:'application/octet-stream',buffer:Buffer.from('invalid')
    })
    await page.waitForFunction(()=>document.querySelector('#notice').textContent.includes('backup'))
    assert(!await page.isVisible('body > canvas'))
    assert(await page.evaluate(()=>!globalThis.bluefinConnectStorage && !localStorage.getItem('bluefin.browser.v1')))
    await page.reload()
    await page.waitForFunction(()=>!document.querySelector('#unlock').disabled)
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
    assert.equal(external.size + topics.size, 0, 'Cancelled enrollment cannot start Home')
    await unlock()
    await page.waitForTimeout(1000)
    for (const medium of ['film', 'television', 'podcast', 'ebook', 'audiobook', 'cover']) {
      assert(topics.has(medium), 'Missing automatic Home request for ' + medium)
    }
    assert(topics.has('album') || topics.has('song'), 'Missing automatic Home music')
    // A slow decoder can need feedback before a room has been mounted.
    // Exercise the real timer, CSS cascade and recovery on that path.
    await page.evaluate(() => {
      const clip = document.createElement('video')
      clip.id = 'buffering-test'
      clip.hidden = clip.autoplay = true
      document.body.append(clip)
      bluefinPlaying(clip, 'Buffering test', '', false)
      clip.dispatchEvent(new Event('waiting'))
    })
    const badge = page.locator('#playback-notice')
    await badge.waitFor({state:'visible'})
    assert.equal(await badge.locator('[role=status]').textContent(), 'Loading…')
    const surfaces = await page.evaluate(() => {
      const status = document.querySelector('#media-status')
      status.textContent = 'Loading…'
      const read = el => {
        const style = getComputedStyle(el)
        return [style.backgroundColor,style.backdropFilter || style.webkitBackdropFilter]
      }
      const controls = ['#playback-notice','#update','#media-status','#pair-show','#pair-entry']
      const glass = controls.map(id => read(document.querySelector(id)))
      document.body.toggleAttribute('data-opaque',true)
      const opaque = read(document.querySelector('#playback-notice'))
      document.body.removeAttribute('data-opaque')
      status.textContent = ''
      const clip = document.querySelector('#buffering-test')
      clip.dispatchEvent(new Event('canplay'))
      return {glass, opaque, recovered:document.querySelector('#playback-notice').hidden}
    })
    for (const [fill, filter] of surfaces.glass) {
      assert.equal(fill, 'rgba(0, 0, 0, 0)')
      assert.match(filter, /blur\(/)
      assert.match(filter, /bf-shell-lens-(pill|deck)/)
    }
    assert.notEqual(surfaces.opaque[0], 'rgba(0, 0, 0, 0)')
    assert.equal(surfaces.opaque[1], 'none')
    assert(surfaces.recovered)
    await page.evaluate(() => {
      const clip = document.querySelector('#buffering-test')
      bluefinStopped(clip)
      clip.remove()
    })
    const mediaInfo = await page.evaluate(async () => {
      const boot = document.querySelector('script[src$="/boot.js"]').src
      const { localQuality } = await import(new URL('bluefin_gpui.js', boot))
      const inspect = bytes => localQuality(new Blob([bytes], { type: 'audio/aac' }))
      return [await inspect('fLaC'), await inspect(new Uint8Array([255,251,144]))]
    })
    assert.deepEqual(mediaInfo, [{ audioCodec: 'flac' }, {}])
    // Reproduce slow delivery of coalesced moves, followed by a release
    // in the same task. A real 60 ms sampling interval still carries speed.
    const glide = await page.evaluate(async () => {
      const canvas = document.querySelector('canvas')
      const raf = window.requestAnimationFrame
      const density = () => {
        const box = canvas.getBoundingClientRect()
        if (Math.abs(canvas.width - box.width * devicePixelRatio) > 1 ||
            Math.abs(canvas.height - box.height * devicePixelRatio) > 1) {
          throw new Error('Unexpected change in backing density')
        }
      }
      density()
      const frame = async () => {
        await new Promise(resolve => raf.call(window, resolve))
        density()
      }
      let requests = 0
      window.requestAnimationFrame = callback => {
        ++requests
        return raf.call(window, callback)
      }
      try {
        const start = performance.now() - 15
        for (const [type, y, ms] of [['down',610,0],['move',565,60],['move',520,120],['up',520,135]]) {
          if (type === 'move') await new Promise(resolve => setTimeout(resolve, 60))
          const event = new PointerEvent('pointer' + type, {
            pointerType:'touch', isPrimary:true, pointerId:45, bubbles:true, cancelable:true,
            clientX:210, clientY:y, button:0, buttons:type === 'up' ? 0 : 1
          })
          Object.defineProperty(event, 'timeStamp', { value:start + ms })
          canvas.dispatchEvent(event)
          density()
        }
        await frame()
        await frame()
        requests = 0
        await frame()
        await frame()
        await frame()
        return requests
      } finally {
        window.requestAnimationFrame = raf
      }
    })
    assert(glide >= 2, 'Coalesced swipe lost momentum on release')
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
    assert.equal(await page.locator('video').count(),0, 'Browsing has no idle player')
    if (file) await localPlayback(() => page.touchscreen.tap(169, 32))
    const drag = async (x,y,dx,dy,hold=false,cancel=false) => {
      const finger=(type,x,y)=>cdp.send('Input.dispatchTouchEvent',{
        type:'touch'+type, touchPoints:type==='End'||type==='Cancel'?[]:[{x,y,id:1}]
      })
      await finger('Start',x,y)
      if (hold) await page.waitForTimeout(510)
      for(let i=1;i<=5;i++) await finger('Move',x+i*dx/5,y+i*dy/5)
      await finger(cancel?'Cancel':'End')
      await page.waitForTimeout(390)
    }
    const order = () => page.evaluate(()=>JSON.parse(bluefinPreferences.getItem('bluefin.gpui.navigation.v1')||'[]'))
    // The same translucent rim over high-contrast art can round a handful
    // of channels differently after a compositing pass. Keep the entire
    // strip, including its corners, and reject even a single shifted glyph.
    const strip = () => page.screenshot({clip:{x:17,y:781,width:300,height:40}})
    const sameStrip = async (a,b) => {
      if (a.equals(b)) return true
      return page.evaluate(async images => {
        const [first,second] = await Promise.all(images.map(async bytes => {
          const image = await createImageBitmap(new Blob([bytes], {type:'image/png'}))
          const canvas = document.createElement('canvas')
          canvas.width = image.width
          canvas.height = image.height
          const ctx = canvas.getContext('2d')
          ctx.drawImage(image,0,0)
          image.close()
          return ctx.getImageData(0,0,canvas.width,canvas.height).data
        }))
        if (first.length !== second.length) return false
        let changed = 0
        for (let i=0;i<first.length;i+=4) {
          let peak = 0
          for (let c=0;c<4;c++) peak = Math.max(peak,Math.abs(first[i+c]-second[i+c]))
          if (peak > 4 || (peak && ++changed > first.length/4000)) return false
        }
        return true
      },[new Uint8Array(a),new Uint8Array(b)])
    }
    const before=await strip()
    await drag(260,803,-204,0)
    assert(!await sameStrip(before,await strip()),'A bar swipe did not move the destinations')
    await drag(50,803,204,0)
    assert(await sameStrip(before,await strip()),'The return swipe changed the selected destination')
    assert.deepEqual(await order(),[],'A swipe persisted a reorder')
    await drag(123,803,145,0,true,true)
    assert.deepEqual(await order(),[],'Cancelled drag persisted')
    await drag(123,803,145,0,true)
    const changed=await order()
    assert.deepEqual(changed.slice(0,4),['Home','TV Shows','Live TV','Movies'])
    assert.equal(new Set(changed).size,15)
    assert(changed.includes("Radio"))
    await page.emulateMedia({reducedMotion:'reduce'})
    await page.setViewportSize({width:844,height:390})
    await page.waitForTimeout(650)
    // The same touch bar is centered in landscape. Move the second
    // destination two places right, with reduced motion enabled.
    await drag(330,348,258,0,true)
    assert.deepEqual((await order()).slice(0,4),['Home','Live TV','Movies','TV Shows'])
    await page.emulateMedia({reducedMotion:'no-preference'})
    await page.setViewportSize({width: 1200, height: 820})
    await page.waitForTimeout(1000)
    if (process.env.BLUEFIN_QA_CAPTURE) await page.screenshot({path: join(process.env.BLUEFIN_QA_CAPTURE,'opened.png')})
    await Promise.all([page.waitForEvent('load'), page.evaluate(() => window.dispatchEvent(new Event('bluefin-lock')))])
    assert.equal(await page.evaluate(() => typeof globalThis.bluefinPreferences),'undefined')
    await checkGate()
    await unlock()
    assert.deepEqual((await order()).slice(0,4),['Home','Live TV','Movies','TV Shows'])
    assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.test')),'private-value')
    // Mirror the Apple host test. Only the full menu can reorder Home
    // with Alt-Down. Tap before the vertical fling has time to settle.
    await page.setViewportSize({width:390,height:720})
    await page.waitForTimeout(650)
    for (const [type,y] of [['touchStart',566],['touchMove',476],['touchMove',388],['touchEnd',0]]) {
      await cdp.send('Input.dispatchTouchEvent', {type,touchPoints:y ? [{x:234,y,id:1}] : []})
    }
    await page.touchscreen.tap(344,678)
    await page.keyboard.press('Alt+ArrowDown')
    assert.deepEqual((await order()).slice(0,2),['Live TV','Home'],'First tap during momentum missed the floating menu')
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
    assert.deepEqual([...external], [], 'Unexpected third-party requests')
    assert.deepEqual(beforeUnlock, [])
    console.log('Passkey registration, real GPUI canvas, encrypted write, lock, unlock, tamper rejection passed.')
  } finally {
    console.log('Static GETs', received.length, 'Rejected paths', invalid, 'Blocked remote hosts', [...external])
  }
} finally { await browser.close() }
