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
// The optional upload test needs a hardware-backed queue and a playing clip.
const roomFrames = process.env.BLUEFIN_TEST_ROOM_FRAMES === '1'
if (roomFrames) assert(process.env.BLUEFIN_TEST_WEBM, 'Set BLUEFIN_TEST_WEBM to a long, low-fps clip')
const browser = await chromium.launch({ args: [
  '--enable-unsafe-swiftshader','--use-gl=angle',roomFrames ? '--use-angle=vulkan' : '--use-angle=swiftshader','--enable-webgl',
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
  const policy = JSON.parse(readFileSync(join(root,'mesh-policy.json'),'utf8'))
  const permitted = new Set(policy.relays.flatMap(value => {
    const url = new URL(value)
    return [url.origin, url.origin.replace(/\.$/,'')]
  }))
  let recoveringLibrary = false
  await ctx.route('**/*', async route => {
    const request = route.request()
    const url = new URL(request.url())
    if (url.origin !== origin) {
      // Discovery may use only configured relay probes after an explicit
      // existing-passkey login. Reject credentials, query strings or bodies.
      if (recoveringLibrary && permitted.has(url.origin) && url.pathname === '/ping' &&
          !url.search && !request.headers().authorization && !request.headers().cookie &&
          request.method() === 'GET' && !request.postData()) return route.abort()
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
          const actions = document.querySelector('#gate .actions').getBoundingClientRect()
          // New profiles also have recovery actions below the first button.
          const notice = document.querySelector('#notice')
          if (!notice.textContent && nav.top-actions.bottom > 40) return false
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
    const localPlayback = async (trigger, direct) => {
      // Exercise both explicit routes on the same hardware, including
      // machines where the automatic policy detects software rendering.
      await page.evaluate(mode => bluefinPreferences.setItem('bluefin.gpui.rooms', mode), direct ? 'off' : 'on')
      const mark = received.length
      const choice = page.waitForEvent('filechooser', {timeout:5000})
      await trigger()
      await (await choice).setFiles(file)
      await page.waitForTimeout(1200)
      await capture('files-in-app')
      await page.touchscreen.tap(74,360)
      const clip = page.locator('video[src^="blob:"]').first()
      await page.waitForFunction(() => [...document.querySelectorAll('video')].some(v =>
        v.src.startsWith('blob:') && v.videoWidth && v.currentTime > 0.1))
      if (direct) {
        if (await page.evaluate(() => !!document.fullscreenElement)) await page.evaluate(() => document.exitFullscreen())
        await page.waitForFunction(() => document.querySelector('video[data-bluefin-direct]')?.currentTime > 0.4)
        assert.equal(await clip.evaluate(v => v.controls), false)
        const directTransport = page.locator('#bf-tv[data-flat]')
        assert(await directTransport.locator('[data-action=expand]').evaluate(e =>
          e.nextElementSibling?.dataset.action === 'pip'))
        assert(await directTransport.locator('[data-action=play]').isVisible())
        assert(await directTransport.locator('input[aria-label=Seek]').isVisible())
        await directTransport.locator('[data-action=play]').click()
        await page.waitForFunction(() => document.querySelector('video[data-bluefin-direct]')?.paused)
        const stoppedAt = await clip.evaluate(v => v.currentTime)
        await page.waitForTimeout(4500)
        assert(await directTransport.evaluate(e => e.hasAttribute('data-away')))
        assert.equal(await directTransport.locator('.bar').evaluate(e => Number(getComputedStyle(e).opacity)), 0)
        assert(Math.abs(await clip.evaluate(v => v.currentTime) - stoppedAt) < 0.05)
        await directTransport.locator('.target').tap()
        await directTransport.locator('[data-action=play]').click()
        await page.waitForFunction(() => !document.querySelector('video[data-bluefin-direct]')?.paused)
        assert.equal(await page.locator('#bf-room').count(), 0)
        assert(!received.slice(mark).some(path => /(?:furnishings|fixtures|lunar|heritage|bay)\.bin$/.test(path)))
        // Presentation changes must preserve the actual decoder and playhead.
        const original = await clip.elementHandle()
        const before = await clip.evaluate(v => ({src:v.currentSrc,time:v.currentTime}))
        await page.locator('#bf-tv[data-flat] [data-action=picture]').click()
        for (const mode of ['on','off','auto']) {
          assert(await page.locator(`#bf-picture [data-action=rooms-${mode}]`).isVisible())
        }
        // Focus and a stationary pointer must not pin a paused transport open.
        const flatControls = page.locator('#bf-tv[data-flat]')
        const roomsButton = flatControls.locator('[data-action=rooms]')
        await roomsButton.focus()
        await roomsButton.hover()
        await page.waitForFunction(() => document.querySelector('#bf-tv')?.hasAttribute('data-away'))
        await page.waitForTimeout(260)
        assert.equal(await flatControls.locator('.bar').evaluate(e => Number(getComputedStyle(e).opacity)), 0)
        await roomsButton.dispatchEvent('keydown', {key:'ArrowRight',bubbles:true})
        assert(!await flatControls.evaluate(e => e.hasAttribute('data-away')))
        await page.locator('#bf-tv[data-flat] [data-action=rooms]').click()
        assert(await page.locator('#bf-rooms [data-action=rooms-auto]').isVisible())
        // Observe the first presentation in the page. With a slow software
        // renderer a round trip to the test driver can exceed the idle delay.
        await page.evaluate(() => {
          const first = new MutationObserver(() => {
            const room = document.querySelector('#bf-room[data-ready]')
            if (!room) return
            window.initialRoomControls = !room.hasAttribute('data-idle')
            first.disconnect()
          })
          first.observe(document.body, {subtree:true, childList:true, attributeFilter:['data-ready']})
        })
        await page.locator('#bf-rooms .room-mode [data-action=rooms-on]').click()
        await page.waitForSelector('#bf-room[data-ready]', {timeout:45000})
        assert(await original.evaluate(v => v.isConnected && !v.hasAttribute('data-bluefin-direct')))
        assert.equal(await page.evaluate(() => window.initialRoomControls),true)
        if (await page.locator('#bf-room').evaluate(r => r.hasAttribute('data-idle'))) {
          await page.touchscreen.tap(22,190)
          await page.waitForSelector('#bf-room:not([data-idle])')
        }
        await page.locator('#bf-room [data-key=view]').click()
        await page.locator('#room-view [data-key=rooms-off]').click()
        await page.waitForSelector('#bf-tv[data-flat]:not([hidden])')
        assert.equal(await page.locator('#bf-room').count(), 0)
        assert(await original.evaluate((v,b) => v.isConnected && v.currentSrc===b.src && v.currentTime>=b.time && !v.paused,before))
        assert.equal(await clip.evaluate(v => v.controls), false)
        assert(await clip.evaluate(v => document.elementFromPoint(36,32) !== v), 'Video intercepted Back')
        if (await directTransport.evaluate(el => el.hasAttribute('data-away'))) {
          await page.touchscreen.tap(22,190)
          await page.waitForSelector('#bf-tv[data-flat]:not([data-away])')
        }
        // Use the rendered hit target, as for tapping the TV below. Waiting
        // for two stable animation frames can outlast the 4s idle timer on
        // SwiftShader when the previous room's work is still draining.
        const exit = await directTransport.locator('[data-action=exit]').evaluate(button => {
          const box = button.getBoundingClientRect()
          const x = box.left + box.width / 2, y = box.top + box.height / 2
          if (!button.contains(document.elementFromPoint(x,y))) throw Error('Back is covered')
          // The compositor may still be retiring the room between
          // hit testing and delivery. Retry only a measured wake tap.
          window.exitTapAction = null
          document.addEventListener('pointerdown', event => {
            window.exitTapAction = event.target.closest('[data-action]')?.dataset.action
          }, {capture:true, once:true})
          return {x,y}
        })
        await page.touchscreen.tap(exit.x, exit.y)
        if (await page.evaluate(() => window.exitTapAction === 'show')) {
          await page.touchscreen.tap(exit.x, exit.y)
        }
        await page.waitForFunction(() => !document.querySelector('video[src^="blob:"]'))
        await page.waitForTimeout(450)
        return
      }
      await page.waitForSelector('#bf-room[data-ready]', {timeout:45000})
      const decoder = await clip.elementHandle()
      if (roomFrames) {
        // Tap the rendered screen itself. Invoking the native button would
        // skip the camera hit test and miss regressions in the seated view.
        const scene = await page.locator('#bf-room').elementHandle()
        const beforeNative = await decoder.evaluate(v => ({url:v.currentSrc, time:v.currentTime}))
        const display = await page.locator('#bf-room canvas').boundingBox()
        await page.touchscreen.tap(display.x + display.width / 2, display.y + display.height / 2)
        await page.waitForFunction(v => document.fullscreenElement === v, decoder)
        await page.waitForFunction(([v,t]) => v.currentTime > t + 1, [decoder,beforeNative.time])
        const nativeTime = await decoder.evaluate(v => v.currentTime)
        await page.evaluate(() => document.exitFullscreen())
        await page.waitForFunction(([v,t]) => !v.hasAttribute('data-native-player')
          && !v.paused && v.currentTime > t + 1, [decoder,nativeTime])
        assert(await scene.evaluate(e => e === document.getElementById('bf-room')))
        assert(await decoder.evaluate((v,url) => v.isConnected && v.currentSrc === url,beforeNative.url))
        console.log('TV tap entered native fullscreen and returned to the same playing decoder and room.')
        // Fullscreen and PiP must be neighbors on both surfaces. WebKit
        // must never receive a muted second player capturing the room.
        const expand = page.locator('#bf-room [data-key=expand]')
        assert(await expand.evaluate(e => e.nextElementSibling?.dataset.key === 'pip'))
        if (await scene.evaluate(r => r.hasAttribute('data-idle'))) {
          await page.touchscreen.tap(22,190)
          await page.waitForSelector('#bf-room:not([data-idle])')
        }
        await expand.tap()
        // The movie button keeps Bluefin controls in the document. Only
        // the TV tap above gives the browser the bare video element.
        await page.waitForFunction(v => document.fullscreenElement === document.documentElement &&
          v.hasAttribute('data-full-video') && !v.controls && !v.hasAttribute('data-native-player') &&
          document.querySelector('#bf-room[data-full-video] [data-key=expand][aria-pressed=true]'),decoder)
        assert(!await page.locator('#bf-room-output').count())
        const second = await decoder.evaluate(v=>v.currentTime)
        await page.waitForFunction(([v,t]) => !v.paused && v.currentTime > t + 1,[decoder,second])
        await page.evaluate(() => document.exitFullscreen())
        await page.waitForFunction(([v,t]) => !document.fullscreenElement &&
          !v.hasAttribute('data-full-video') && !v.hasAttribute('data-native-player') &&
          !v.paused && v.currentTime > t + 1, [decoder,second])
        assert(await scene.evaluate(e => e === document.getElementById('bf-room')))
        assert(await decoder.evaluate((v,url) => v.isConnected && v.currentSrc === url,beforeNative.url))
        console.log('Full screen beside PiP used Bluefin controls with the same playing decoder and room.')
        const counts = await decoder.evaluate(async video => {
          const canvas = document.querySelector('#bf-room canvas')
          const queue = GPUQueue.prototype
          const copy = queue.copyExternalImageToTexture
          let uploads = 0, pictures = 0, draws = 0
          let smallest = Infinity
          const picture = () => {
            pictures++
            id = video.requestVideoFrameCallback(picture)
          }
          let id = video.requestVideoFrameCallback(picture)
          queue.copyExternalImageToTexture = function(source, ...args) {
            if (source.source === video) uploads++
            return copy.call(this, source, ...args)
          }
          try {
            const start = performance.now()
            while (performance.now() - start < 5600) {
              canvas.dispatchEvent(new WheelEvent('wheel', {
                deltaY: draws++ % 20 < 10 ? -4 : 4, bubbles: true, cancelable: true
              }))
              await new Promise(resolve => requestAnimationFrame(resolve))
              smallest = Math.min(smallest, canvas.width * canvas.height)
            }
            return {pictures, uploads, cameraSteps: draws, smallest}
          } finally {
            video.cancelVideoFrameCallback(id)
            queue.copyExternalImageToTexture = copy
          }
        })
        console.log('Room video while zooming', counts)
        assert(counts.pictures >= 8 && counts.cameraSteps > counts.pictures,
          'Use a clip slower than the display that stays playing through the test')
        // The first or last decoder callback can straddle the measurement window.
        assert(counts.uploads > 0 && counts.uploads <= counts.pictures + 2,
          'Camera motion uploaded the same video picture repeatedly')
        // The room can yield pixels while zooming. It must refine after
        // the final camera event without another gesture or a new video.
        assert(counts.smallest > 0 && counts.smallest < 700000)
        await page.waitForFunction(min => {
          const c = document.querySelector('#bf-room canvas')
          return c.width * c.height > min && Math.abs(c.width / c.height - c.clientWidth / c.clientHeight) < 0.005
        }, counts.smallest, {timeout: 5000})
        const hit = key => page.locator('#bf-room [data-key="'+key+'"]').evaluate(b => b.click())
        // A room command must not be mistaken for a numbered scene preset.
        // Enter on a genuine gesture, without fullscreening a canvas stream.
        if (await page.evaluate(() => !!document.fullscreenElement)) {
          await page.evaluate(() => document.exitFullscreen())
        }
        const source = await decoder.evaluate(v => v.currentSrc)
        const screen = page.locator('#room-view [data-key=room-screen]')
        await hit('view')
        assert.equal(await screen.textContent(), 'Full screen room')
        await screen.tap()
        await page.waitForFunction(() => document.fullscreenElement === document.documentElement)
        await hit('view')
        assert.equal(await screen.textContent(), 'Exit full screen room')
        await screen.tap()
        await page.waitForFunction(() => !document.fullscreenElement)
        assert(await decoder.evaluate((v,url) => v.isConnected && !v.paused && v.currentSrc === url, source))
        assert.equal(await page.locator('#bf-room-output').count(), 0)
        const set = (id, value) => page.locator('#bulb-'+id).evaluate((el, v) => {
          el.value = v
          el.dispatchEvent(new Event('input', {bubbles:true}))
        }, value)
        await hit('lighting')
        await hit('advanced-lights')
        const fixtures = page.locator('#bf-fixtures')
        assert(await fixtures.locator('option').count() >= 2)
        // Reset restores the room even if automatic dimming already
        // faded every lamp by the end of the decoder measurement.
        await fixtures.selectOption({index:0})
        await hit('bulb-reset')
        await fixtures.selectOption({index:1})
        await set('level', '21')
        await set('kelvin', '4700')
        await fixtures.selectOption({index:2})
        assert.equal(await page.locator('#bulb-level').inputValue(), '100')
        await set('rgb', '#ff0033')
        await fixtures.selectOption({index:1})
        assert.equal(await page.locator('#bulb-level').inputValue(), '21')
        assert.equal(await page.locator('#bulb-kelvin').inputValue(), '4700')
        await hit('bulb-reset')
        assert.equal(await page.locator('#bulb-level').inputValue(), '100')
        await fixtures.selectOption({index:2})
        assert.equal(await page.locator('#bulb-rgb').inputValue(), '#ff0033')
        await fixtures.selectOption({index:0})
        await hit('bulb-reset')
        assert.notEqual(await page.locator('#bulb-rgb').inputValue(), '#ff0033')
        assert.equal(await fixtures.locator('option').first().textContent(), 'All lights')
        await fixtures.selectOption({label:'Add group…'})
        const title = page.locator('#bulb-title')
        // Measure both widths in the same layout after the editor opens.
        await title.waitFor({state:'visible'})
        const ratio = await title.evaluate(async el => {
          await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
          return el.getBoundingClientRect().width / el.closest('fieldset').clientWidth
        })
        assert(ratio >= 0.9, 'Group title does not fill the editor: ' + ratio)
        const member = page.locator('#bulb-members label').first()
        assert((await member.boundingBox()).width > 180)
        await title.fill('Reading')
        await page.locator('#member-0').check()
        await page.locator('#member-2').check()
        await hit('bulb-save')
        await set('level', '44')
        for (const [index,level] of [[1,44],[2,100],[3,44]]) {
          await fixtures.selectOption({index})
          assert.equal(await page.locator('#bulb-level').inputValue(), String(level))
        }
        await fixtures.selectOption({label:'Reading'})
        await hit('bulb-edit')
        await hit('bulb-delete')
        assert.equal(await fixtures.locator('option').filter({hasText:/^Reading$/}).count(),0)
        await hit('lighting')
      }
      // A short fixture may have ended while the room initialized on a
      // software renderer. PiP intentionally rejects finished media.
      await decoder.evaluate(v => {
        v.pause()
        if (v.ended) v.currentTime = 0.1
      })
      await page.waitForFunction(v => !v.ended && !v.seeking && v.readyState >= 2, decoder)
      // The toolbar expands the original movie below Bluefin controls.
      // A swipe or Escape returns to the same paused room.
      const controlled = await decoder.evaluate(v => {
        const room = document.querySelector('#bf-room')
        const canvas = room.querySelector('canvas')
        const button = room.querySelector('[data-key=expand]')
        const src = v.currentSrc
        const returned = () => room === document.querySelector('#bf-room') &&
          v.currentSrc === src && v.isConnected && v.paused && !v.srcObject &&
          !room.hasAttribute('data-full-video') && !v.hasAttribute('data-native-player')
        button.click()
        const full = v.hasAttribute('data-full-video') && !v.controls &&
          getComputedStyle(v).objectFit === 'contain' && getComputedStyle(canvas).opacity === '0'
        for (const type of ['pointerdown','pointerup']) {
          canvas.dispatchEvent(new PointerEvent(type, {bubbles:true, pointerType:'touch',
            pointerId:31, isPrimary:true, clientX:100, clientY:type === 'pointerdown' ? 160 : 310}))
        }
        const swipe = returned()
        button.click()
        room.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))
        return [full, swipe, returned()]
      })
      assert.deepEqual(controlled,[true,true,true])
      if (roomFrames) {
        // Both exits ran in a single task. A delayed browser reply must
        // not leave the whole page fullscreen after the room is restored.
        await page.waitForFunction(v => !document.fullscreenElement &&
          !['data-tv-pending','data-tv-request','data-tv-fullscreen','data-tv-expanded']
            .some(name => v.hasAttribute(name)), decoder, {timeout:5000})
      }
      // A native fullscreen player can enter PiP without using our PiP
      // button. Replay both sides of WebKit's endfullscreen notification.
      const handoff = await decoder.evaluate(async v => {
        const room = document.querySelector('#bf-room')
        const src = v.currentSrc
        const emit = name => v.dispatchEvent(new Event(name))
        let mode = 'inline', hidden = false
        const visible = value => {
          hidden = !value
          document.dispatchEvent(new Event('visibilitychange'))
        }
        const set = value => {
          mode = value
          emit('webkitpresentationmodechanged')
        }
        const results = []
        Object.defineProperty(document,'hidden',{configurable:true,get:()=>hidden})
        Object.defineProperties(v,{
          webkitPresentationMode:{configurable:true,get:()=>mode},
          webkitEnterFullscreen:{configurable:true,value(){
            mode = 'fullscreen'
            emit('webkitbeginfullscreen')
            emit('webkitpresentationmodechanged')
          }},
          webkitSetPresentationMode:{configurable:true,value:set}
        })
        try {
          for (const order of ['hidden-first','pip-first','end-first','standard-first']) {
            room.querySelector('[data-key=native]').click()
            const enabled = mode === 'fullscreen' && !v.hasAttribute('disablepictureinpicture')
            if (order === 'hidden-first') visible(false)
            if (order === 'end-first') {
              emit('webkitendfullscreen')
              await new Promise(resolve => setTimeout(resolve, 60))
            }
            if (order === 'standard-first') emit('enterpictureinpicture')
            set('picture-in-picture')
            if (order !== 'end-first') emit('webkitendfullscreen')
            visible(false)
            const kept = enabled && mode === 'picture-in-picture' && !v.hasAttribute('disablepictureinpicture') &&
              v.dataset.nativePlayer === 'pip' && v.dataset.bluefinPip === 'active'
            visible(true)
            set('inline')
            emit('leavepictureinpicture')
            results.push(kept && v.hasAttribute('disablepictureinpicture') && !v.hasAttribute('data-native-player') &&
              v.isConnected && !v.srcObject && v.currentSrc === src && room === document.querySelector('#bf-room'))
          }
          // TV, Done, then the room PiP button. An end event before
          // inline must not consume the new gesture. While hidden, mode
          // changes belong to the original PiP presentation.
          for (const order of ['end-first','leave-first','begin-first','hidden-restore','paused-before-hide']) {
            room.querySelector('[data-key=native]').click()
            if (order === 'end-first') emit('webkitendfullscreen')
            set('inline')
            if (order !== 'end-first') emit('webkitendfullscreen')
            room.querySelector('[data-key=pip]').click()
            const started = mode === 'picture-in-picture' && v.dataset.nativePlayer === 'pip'
            // On iOS the paused player's fullscreen event can precede the
            // hidden notification. It must not tear down the PiP session.
            if (order === 'paused-before-hide') set('fullscreen')
            visible(false)
            if (order === 'leave-first') emit('leavepictureinpicture')
            if (order === 'begin-first') emit('webkitbeginfullscreen')
            set('fullscreen')
            const kept = mode === 'fullscreen' && v.dataset.nativePlayer === 'pip' &&
              !v.hasAttribute('disablepictureinpicture') && v.dataset.bluefinPip === 'active'
            if (order !== 'hidden-restore') set('picture-in-picture')
            visible(true)
            if (order !== 'hidden-restore') {
              if (order === 'leave-first') emit('leavepictureinpicture')
              if (order === 'begin-first') emit('webkitbeginfullscreen')
              set('fullscreen')
            }
            // A visible WebKit restore waits for the same 180 ms settle
            // interval as a hidden restore, including a paused movie.
            await new Promise(resolve => setTimeout(resolve, 300))
            results.push(started && kept && mode === 'inline' && v.hasAttribute('disablepictureinpicture') &&
              !v.hasAttribute('data-native-player') && !v.hasAttribute('data-bluefin-pip') &&
              v.isConnected && !v.srcObject && v.currentSrc === src && v.paused &&
              room === document.querySelector('#bf-room'))
          }
        } finally {
          delete document.hidden
          delete v.webkitPresentationMode
          delete v.webkitEnterFullscreen
          delete v.webkitSetPresentationMode
        }
        return results
      })
      assert.deepEqual(handoff,Array(9).fill(true))
      // Simulate a host ignoring the opt-out on app switch, then an
      // intentional PiP request on the same, genuinely decoded video.
      const pip = await decoder.evaluate(async v => {
        const disabled = () => v.hasAttribute('disablepictureinpicture')
        const result = [disabled()]
        let mode = 'picture-in-picture'
        Object.defineProperties(v,{
          webkitPresentationMode:{configurable:true,get:()=>mode},
          webkitSetPresentationMode:{configurable:true,value:next=>{
            if (next === 'picture-in-picture') result.push(disabled())
            mode=next
            v.dispatchEvent(new Event('webkitpresentationmodechanged'))
          }},
          requestPictureInPicture:{configurable:true,value:async()=>{
            result.push(disabled())
            v.dispatchEvent(new Event('enterpictureinpicture'))
          }}
        })
        document.dispatchEvent(new Event('visibilitychange'))
        result.push(mode)
        mode = 'picture-in-picture'
        v.dispatchEvent(new Event('webkitpresentationmodechanged'))
        result.push(mode)
        document.querySelector('#bf-room [data-key=pip]').click()
        document.dispatchEvent(new Event('visibilitychange'))
        result.push(mode)
        result.push(disabled())
        // The decoder keeps native media dimensions while the room remains
        // mounted. Safari returning from PiP must restore that same room.
        result.push(v.getAttribute('data-native-player'))
        mode = 'fullscreen'
        v.dispatchEvent(new Event('webkitpresentationmodechanged'))
        // An intermediate fullscreen event may be followed by a hidden
        // notification. Never tear down PiP in the same task. A confirmed
        // foreground exit must eventually restore this same decoder.
        result.push(mode, v.getAttribute('data-native-player'))
        v.dispatchEvent(new Event('leavepictureinpicture'))
        await new Promise(resolve => setTimeout(resolve, 350))
        result.push(mode, v.hasAttribute('data-native-player'), disabled())
        delete v.webkitPresentationMode
        delete v.webkitSetPresentationMode
        delete v.requestPictureInPicture
        return result
      })
      assert.deepEqual(pip,[true,'inline','inline',false,'picture-in-picture',false,'pip','fullscreen','pip','inline',false,true])
      // Native presentation borrows the same decoder and returns to the
      // mounted scene. Entry and Done must not seek, load or replace it.
      const native = await decoder.evaluate(v => {
        const room = document.getElementById('bf-room')
        const src = v.currentSrc, time = v.currentTime, object = v.srcObject
        const original = v.webkitEnterFullscreen
        v.webkitEnterFullscreen = () => v.dispatchEvent(new Event('webkitbeginfullscreen'))
        document.querySelector('#bf-room [data-key=native]').click()
        const entered = v.getAttribute('data-native-player') === 'fullscreen'
        v.dispatchEvent(new Event('webkitendfullscreen'))
        const returned = !v.hasAttribute('data-native-player') && document.getElementById('bf-room') === room
        if (original) v.webkitEnterFullscreen = original
        else delete v.webkitEnterFullscreen
        return [entered, returned, v.currentSrc === src, v.currentTime === time, v.srcObject === object]
      })
      assert.deepEqual(native,[true,true,true,true,true])
      if (roomFrames) {
        // Explicit fixture and TV lighting belong to the profile, not the
        // lifetime of the canvas or a transient playback fade.
        await page.evaluate(() => {
          const set = (id,value) => {
            const el = document.getElementById(id)
            el.value = value
            for (const type of ['input','change']) el.dispatchEvent(new Event(type,{bubbles:true}))
          }
          document.querySelector('#bf-room [data-key=lighting]').click()
          set('bulb-level',43)
          set('bf-screen-light',71)
          document.querySelector('#bf-room [data-key=panel-done]').click()
        })
        assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.auto-dim.v1')), 'off')
        // Paused presentations cannot rely on the next timeupdate for their toolbar.
        const pausedAt = await decoder.evaluate(v => v.currentTime)
        await decoder.evaluate(v => v.dispatchEvent(new Event('volumechange')))
        await page.locator('#bf-room [data-key=view]').click()
        await page.locator('#room-view [data-key=rooms-off]').click()
        await page.waitForFunction(v => v.isConnected && v.hasAttribute('data-bluefin-direct')
          && !document.querySelector('#bf-room'), decoder)
        assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.rooms')), 'off')
        await page.locator('#bf-tv[data-flat] [data-action=rooms]').click()
        await page.locator('#bf-rooms .room-mode [data-action=rooms-on]').click()
        await page.waitForSelector('#bf-room[data-ready]', {timeout:45000})
        assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.rooms')), 'on')
        await page.locator('#bf-room [data-key=lighting]').evaluate(el => el.click())
        assert.equal(await page.locator('#bf-room [data-key=fade]').getAttribute('aria-pressed'), 'false')
        assert.equal(await page.locator('#bulb-level').inputValue(), '43')
        assert.equal(await page.locator('#bf-screen-light').inputValue(), '71')
        await page.locator('#bf-room [data-key=panel-done]').first().evaluate(el => el.click())
        assert(await decoder.evaluate(v => v.isConnected && v.paused && !v.hasAttribute('data-bluefin-direct')))
        assert(Math.abs(await decoder.evaluate(v => v.currentTime) - pausedAt) < 0.05)
      }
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
    assert.equal(await page.locator('#backup-file').getAttribute('accept'), '.bf,.bluefin,application/octet-stream')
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
    // Cancelled enrollment must leave the choice of session to the user.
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
    assert.deepEqual([...topics], [], 'The default Home must not fetch unreviewed titles or artwork')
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
    assert(await badge.locator('progress').isVisible())
    assert.match(await badge.locator('#buffer-stats').textContent(),/buffered · [0-9]+s elapsed/)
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
    // Playback notices need a contrast floor over video. Pairing retains clear glass.
    for (const [i, [fill, filter]] of surfaces.glass.entries()) {
      assert.equal(fill, i < 3 ? 'rgba(4, 8, 16, 0.63)' : 'rgba(0, 0, 0, 0)')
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
    // Check both GPUI canvas entry points, including a fresh account with
    // no selected server. Done should return to the screen that opened it.
    const management = page.locator('#media-storage[open]')
    const accessTab = management.getByRole('button',{name:'Access',exact:true})
    const done = management.getByRole('button',{name:'Done',exact:true})
    await page.touchscreen.tap(347,29)
    await page.locator('#pair-storage').waitFor({timeout:7000})
    await capture('connect')
    await page.locator('#pair-storage').tap({timeout:7000})
    await accessTab.waitFor({timeout:7000})
    assert.equal(await page.locator('#connect-dialog').evaluate(el=>getComputedStyle(el).visibility),'hidden')
    await capture('connect-access')
    await done.tap()
    await page.locator('#pair-close').tap()
    await page.locator('#connect-dialog').waitFor({state:'hidden'})
    // The toolbar dialog now returns to Home. Enter Settings independently
    // through More, with Settings last in this fresh profile's 17 sections.
    await page.waitForTimeout(350)
    await capture('home-after-connect')
    await page.touchscreen.tap(344,802)
    await page.waitForTimeout(350)
    for (let i=1;i<17;++i) await page.keyboard.press('ArrowDown')
    await page.keyboard.press('Enter')
    await page.waitForTimeout(650)
    await capture('settings')
    const settingsRoute = await page.evaluate(() => history.state)
    await page.touchscreen.tap(114,164)
    await accessTab.waitFor({timeout:7000})
    await page.waitForFunction(previous => history.state !== previous, settingsRoute, {timeout:7000})
    await done.tap()
    // Settings opens storage directly. Its parent Connect dialog is already
    // hidden. Wait for the sheet and the asynchronous history.back() before
    // clearing the profile, or that navigation can cancel the next reload.
    await management.waitFor({state:'hidden',timeout:7000})
    await page.waitForFunction(previous => history.state === previous, settingsRoute, {timeout:7000})
    await page.locator('#connect-dialog').waitFor({state:'hidden',timeout:7000})
    // A second browser profile with the same discoverable credential creates
    // fresh encrypted local state, without registering another passkey.
    const first = await page.evaluate(() => {
      const before = JSON.parse(localStorage.getItem('bluefin.browser.v1'))
      localStorage.clear()
      return before
    })
    await page.reload()
    assert.deepEqual([...external], [], 'Unexpected requests before passkey return')
    recoveringLibrary = true
    await page.locator('#existing').click()
    await page.locator('canvas').first().waitFor({ state: 'visible' })
    // The test blocks remote discovery. The passkey surface must let
    // someone use the local app while that lookup is still pending.
    await page.waitForFunction(() => !document.querySelector('#gate') ||
      document.querySelector('#browse-now')?.hidden === false, null, {timeout:5000})
    if (await page.locator('#browse-now').isVisible()) await page.locator('#browse-now').tap()
    await page.locator('#gate').waitFor({state:'detached',timeout:3000})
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
    if (file) {
      const choose = () => page.touchscreen.tap(169, 32)
      await localPlayback(choose, true)
      await localPlayback(choose, false)
      await page.evaluate(() => bluefinPreferences.setItem('bluefin.gpui.rooms', 'auto'))
    }
    const drag = async (x,y,dx,dy,hold=false,cancel=false) => {
      const finger=(type,x,y)=>cdp.send('Input.dispatchTouchEvent',{
        type:'touch'+type, touchPoints:type==='End'||type==='Cancel'?[]:[{x,y,id:1}]
      })
      await finger('Start',x,y)
      if (hold) await page.waitForTimeout(510)
      for(let i=1;i<=5;i++) await finger('Move',x+i*dx/5,y+i*dy/5)
      // Release a stopped finger on both legs. The rail samples wall time
      // and carries velocity for up to 65 ms. With back-to-back CDP calls
      // two equal drags can otherwise have different flick distances.
      if (!hold && !cancel) {
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))))
        await page.waitForTimeout(100)
      }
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
    // The software renderer may finish its animation after the nominal
    // delay on a busy worker. Require consecutive matching frames without
    // changing the pixel tolerance or sending an extra gesture.
    const settledStrip = async () => {
      let last = await strip()
      const until = Date.now() + 6000
      let stable = 0
      while (Date.now() < until) {
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))))
        const next = await strip()
        stable = await sameStrip(last,next) ? stable+1 : 0
        if (stable >= 2) return next
        last = next
      }
      assert.fail('The navigation strip never settled')
    }
    const before=await settledStrip()
    await drag(260,803,-204,0)
    assert(!await sameStrip(before,await settledStrip()),'A bar swipe did not move the destinations')
    await drag(50,803,204,0)
    assert(await sameStrip(before,await settledStrip()),'The return swipe changed the selected destination')
    assert.deepEqual(await order(),[],'A swipe persisted a reorder')
    await drag(123,803,145,0,true,true)
    assert.deepEqual(await order(),[],'Cancelled drag persisted')
    await drag(123,803,145,0,true)
    const changed=await order()
    assert.deepEqual(changed.slice(0,4),['Home','TV Shows','Live TV','Movies'])
    assert.equal(new Set(changed).size,17)
    assert(changed.includes('Remote'))
    assert(changed.includes("Radio"))
    assert(changed.includes("Games"))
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
    // A browser without any credential manager can still create a one-use
    // device link. It must not borrow the saved profile's authority or state.
    const restricted = await ctx.newPage()
    restricted.setDefaultTimeout(20000)
    restricted.on('pageerror', e => errors.push(e.message))
    await restricted.addInitScript(() => {
      Object.defineProperty(globalThis, 'PublicKeyCredential', {value:undefined})
      Object.defineProperty(navigator, 'credentials', {value:undefined})
    })
    const owned = () => page.evaluate(async () => ({
      encrypted: localStorage.getItem('bluefin.browser.v1'),
      draft: localStorage.getItem('bluefin.enrollment.v1'),
      protectedStores: (await indexedDB.databases()).map(db=>db.name)
        .filter(name=>/^bluefin[-.](device|mesh|media)/.test(name)).sort()
    }))
    const lockedState = await owned()
    assert(lockedState.encrypted)
    await restricted.goto(origin)
    await restricted.locator('#unlock:enabled').waitFor()
    assert.equal(await restricted.locator('#unlock').innerText(), 'Connect for this session')
    assert.equal(await restricted.locator('#existing, #restore, #session').filter({visible:true}).count(),0)
    await restricted.locator('#unlock').tap()
    await restricted.locator('body > canvas').first().waitFor()
    assert(await restricted.evaluate(() => {
      const storage = globalThis.bluefinConnectStorage
      if (!storage?.temporary || Object.keys(storage).length !== 1 ||
          globalThis.bluefinRemote || globalThis.bluefinSaveProfile ||
          bluefinPreferences.getItem('bluefin.gpui.test') !== null) return false
      bluefinPreferences.setItem('bluefin.gpui.test','temporary-only')
      return true
    }))
    await restricted.waitForTimeout(750)
    await restricted.touchscreen.tap(307,29)
    await restricted.locator('#pair-show').waitFor()
    assert.equal(await restricted.locator('#pair-scope').inputValue(),'device')
    assert(!await restricted.locator('#pair-recovery').isVisible())
    await restricted.locator('#pair-show').tap()
    await restricted.locator('#pair-qr[src]').waitFor({state:'attached'})
    assert.deepEqual(await owned(), lockedState)
    await Promise.all([restricted.waitForEvent('load'), restricted.evaluate(() => dispatchEvent(new Event('bluefin-lock')))])
    await restricted.locator('#unlock:enabled').waitFor()
    assert(await restricted.evaluate(()=>!globalThis.bluefinPreferences && !globalThis.bluefinConnectStorage))
    assert.deepEqual(await owned(), lockedState)
    // The remembered installation must survive lock with a real device
    // journal, without gaining a passkey-derived capability.
    await restricted.locator('#browser-link').tap()
    await restricted.locator('body > canvas').first().waitFor()
    const space = await restricted.evaluate(async () => {
      const s = bluefinConnectStorage
      if (!s.restricted || s.rejoin || s.passkeyProfile || bluefinRemote || bluefinSaveProfile ||
          bluefinPreferences.getItem('bluefin.gpui.test') !== null) return
      for (const key of [s.deviceKey,s.libraryKey,s.mediaKey]) {
        if (key.extractable || key.algorithm.name !== 'AES-GCM' || key.algorithm.length !== 256) return
      }
      bluefinPreferences.setItem('bluefin.gpui.test','browser-only')
      return s.namespace
    })
    assert.match(space,/^[A-Za-z0-9_-]{43}$/)
    await restricted.waitForTimeout(750)
    await restricted.touchscreen.tap(307,29)
    await restricted.locator('#pair-show').waitFor()
    assert(!await restricted.locator('#pair-recovery').isVisible())
    assert(!await restricted.locator('#pair-find').isVisible())
    await restricted.locator('#pair-show').tap()
    await restricted.locator('#pair-qr[src]').waitFor({state:'attached'})
    await restricted.waitForFunction(() => bluefinPreferences.getItem('bluefin.gpui.rememberLinks') === 'true')
    const journal = () => restricted.evaluate(async () => {
      const request = indexedDB.open('bluefin-device-links-v1-' + bluefinConnectStorage.namespace)
      const db = await new Promise((resolve,reject) => {
        request.onsuccess = () => resolve(request.result)
        request.onerror = () => reject(request.error)
      })
      try {
        const get = db.transaction('vault').objectStore('vault').get('record')
        const record = await new Promise((resolve,reject) => {
          get.onsuccess = () => resolve(get.result)
          get.onerror = () => reject(get.error)
        })
        const bytes = await crypto.subtle.decrypt({name:'AES-GCM',iv:record.iv,
          additionalData:new TextEncoder().encode(db.name)},bluefinConnectStorage.deviceKey,record.bytes)
        return bytes.byteLength > 0 && record.revision
      } finally { db.close() }
    })
    // Use the packaged Rust API. No signing input comes from browser storage
    // except the browser's own two keys. No private fields cross this API.
    const member = () => restricted.evaluate(async () => {
      const boot = document.querySelector('script[src$="/boot.js"]').src
      const {webDeviceLinks} = await import(new URL('bluefin_gpui.js', boot))
      const input = JSON.stringify({operation:'requestMembership',server:'ab'.repeat(32),
        account:Array(32).fill(19),head:Array(32).fill(37)})
      for (let i=0; i<80; i++) {
        try {
          const {membershipRequest:r} = JSON.parse(await webDeviceLinks(input,true))
          if (r.role !== 'browser' || Object.keys(r).sort().join(',') !==
              'device,device_proof,installation,installation_proof,role' ||
              !r.installation_proof.length || !r.device_proof.length ||
              Object.keys(r.device).sort().join(',') !== 'ed,pq' ||
              Object.keys(r.installation).sort().join(',') !== 'ed,pq' ||
              r.device.ed.join() === r.installation.ed.join()) return null
          return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',
            new TextEncoder().encode(JSON.stringify([r.device,r.installation])))))
        } catch (error) {
          if (!String(error).includes('Another device operation is still finishing')) throw error
          await new Promise(resolve=>setTimeout(resolve,50))
        }
      }
    })
    const enrolledKeys = await member()
    assert.equal(enrolledKeys?.length,32)
    const journalRevision = await journal()
    assert(journalRevision > 0)
    await Promise.all([restricted.waitForEvent('load'), restricted.evaluate(() => dispatchEvent(new Event('bluefin-lock')))])
    await restricted.locator('#browser-link').tap()
    await restricted.waitForFunction(() => !!globalThis.bluefinConnectStorage)
    assert.equal(await restricted.evaluate(() => bluefinConnectStorage.namespace),space)
    assert.equal(await restricted.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.test')),'browser-only')
    assert((await journal()) >= journalRevision)
    await restricted.locator('body > canvas').first().waitFor()
    assert.deepEqual(await member(),enrolledKeys)
    assert.equal((await owned()).encrypted, lockedState.encrypted)
    await restricted.reload()
    await restricted.evaluate(space => localStorage.setItem('bluefin.restricted.v1.'+space,'{}'),space)
    await restricted.locator('#browser-link').tap()
    await restricted.waitForFunction(() => document.querySelector('#notice').textContent.includes('saved browser link'))
    assert(await restricted.evaluate(() => !globalThis.bluefinConnectStorage))
    assert.equal((await owned()).encrypted, lockedState.encrypted)
    console.log('Remembered provider-free journal, lock, profile separation and damaged settings rejection passed.')
    await restricted.close()
    console.log('Provider-free tab, isolated device link, lock and saved-profile preservation passed.')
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
    // More still has Home selected at slot one. Reach Games without a
    // pointer, then use a touch and a held standard controller button.
    const games = (await order()).indexOf('Games')
    for (let i=1;i<games;++i) await page.keyboard.press('ArrowDown')
    await page.waitForTimeout(300)
    await capture('games-selected')
    await page.keyboard.press('Enter')
    await page.waitForTimeout(350)
    await capture('games-shelf')
    assert.equal(await page.evaluate(() => window.bluefinPlayingGame === true), false,
      'Selecting Games in More must open the shelf without launching the selected game')
    await page.keyboard.press('Enter')
    await page.waitForFunction(() => window.bluefinPlayingGame === true)
    await page.waitForTimeout(350)
    await capture("games-play")
    assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.puzzles.v1')), null, 'Opening a game must not make the first move')
    await page.touchscreen.tap(150,365)
    await capture("games-turn")
    const turns = () => JSON.parse(bluefinPreferences.getItem('bluefin.gpui.puzzles.v1') || '[[]]')[0][1]
    await page.waitForFunction(turns => {
      const save = bluefinPreferences.getItem('bluefin.gpui.puzzles.v1')
      return save && JSON.parse(save)[0][1] === turns
    },1)
    await page.evaluate(() => Object.defineProperty(navigator,'getGamepads',{configurable:true,
      value:()=>[{mapping:'standard',connected:true,axes:[0,0],buttons:[{pressed:true}]}]}))
    await page.waitForFunction(() => JSON.parse(bluefinPreferences.getItem('bluefin.gpui.puzzles.v1'))[0][1] === 2)
    await page.waitForTimeout(500)
    assert.equal(await page.evaluate(turns),2,'Held Select repeated a game action')
    await page.evaluate(()=>delete navigator.getGamepads)
    await page.keyboard.press('Escape')
    await page.keyboard.press('Escape')
    await page.waitForFunction(() => window.bluefinPlayingGame === false)
    await page.waitForTimeout(350)
    // Personal games must be opened by a file gesture. This program
    // draws a single hex glyph and loops without touching any service.
    // All → 2 players → Party → Retro → My games. Add game files is first.
    for (let i=0;i<4;++i) await page.keyboard.press('ArrowRight')
    const filePicker = page.waitForEvent('filechooser')
    await page.keyboard.press('Enter')
    await (await filePicker).setFiles({name:'local-test.ch8',mimeType:'application/octet-stream',
      buffer:Buffer.from([0x60,3,0xf0,0x29,0xd1,0x25,0x12,0x06])})
    await page.waitForTimeout(450)
    await page.keyboard.press('Enter')
    await page.waitForFunction(() => window.bluefinPlayingGame === true)
    await page.waitForTimeout(300)
    await capture('games-chip')
    await page.keyboard.press('Escape')
    await page.keyboard.press('Escape')
    await page.waitForFunction(() => window.bluefinPlayingGame === false)
    assert(!JSON.stringify(await ctx.storageState()).includes('local-test.ch8'))
    // A shared Games bookmark should return to the shelf after unlocking,
    // without opening a title or persisting the navigation choice.
    await page.goto('about:blank')
    await page.goto(origin + '/#games')
    await page.waitForFunction(() => !document.querySelector('#unlock').disabled)
    assert.equal(new URL(page.url()).hash, '')
    await unlock()
    await page.waitForTimeout(600)
    assert(!await page.evaluate(() => window.bluefinPlayingGame))
    await page.keyboard.press('Enter')
    await page.waitForFunction(() => window.bluefinPlayingGame === true)
    await page.keyboard.press('Escape')
    await page.keyboard.press('Escape')
    await page.waitForFunction(() => window.bluefinPlayingGame === false)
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
