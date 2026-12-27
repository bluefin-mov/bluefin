// Opt-in Chromium integration with live public publishers. No signed-in browser profile.
// BLUEFIN_QA_CAPTURE=/existing/private/dir node tests/media-matrix.mjs <static build> [browse discovery books audio podcasts video live sports radio]
// GPUI draws a canvas. Tap positions below are CSS pixels at 390 x 844 in the default navigation order.
// Publisher availability, featured titles, and broadcast schedules vary. Screenshots are optional.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { existsSync, readFileSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
// Set BLUEFIN_LIVE_RELEASE=1 to exercise an already verified production build.
// Keep the local release manifest as a strict allowlist for first-party requests.
const live = process.env.BLUEFIN_LIVE_RELEASE === '1'
const root = resolve(process.argv[2])
const capture = process.env.BLUEFIN_QA_CAPTURE
const origin = 'https://bluefin.mov'
const headers = {}
for (const line of readFileSync(join(root, '_headers'), 'utf8').split('\n').slice(1)) {
  if (!line.startsWith('  ')) break
  const colon = line.indexOf(':')
  headers[line.slice(2, colon)] = line.slice(colon + 1).trim()
}
const mime = { '.woff2':'font/woff2', '.webmanifest':'application/manifest+json', '.svg': 'image/svg+xml', '.js': 'text/javascript', '.html': 'text/html', '.css': 'text/css', '.png': 'image/png', '.json': 'application/json' }

async function openApp(page) {
  // Use the release's own CSP and browser CORS. Only the static origin is served from disk.
  await page.route(origin + '/**', route => {
    const req = route.request()
    const url = new URL(req.url())
    const path = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (req.method() !== 'GET' || url.search || req.postData() || req.headers().cookie ||
        req.headers().authorization) return route.abort()
    if (path === 'catalog/country' || /^catalog\/art\/(movie|tv)\/[1-9]\d{0,9}$/.test(path) || /^catalog\/watch\/(movie|tv)\/[1-9]\d{0,9}\/[A-Z]{2}$/.test(path)) {
      if (live) return route.continue()
      if (path === 'catalog/country') return route.fulfill({ body: 'US', contentType: 'application/octet-stream' })
      return route.fulfill({ status: 503, body: '' })
    }
    if (!existsSync(join(root, path))) return route.abort()
    if (live) return route.continue()
    return route.fulfill({ path: join(root, path), headers, contentType: mime[extname(path)] || 'application/octet-stream' })
  })
  await page.routeWebSocket('**/*', socket => socket.close())
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true,
    hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true, hasHmacSecret: true
  } })
  await page.goto(origin)
  for (let i = 0; i < 2; i++) {
    await page.locator('#unlock').click()
    await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    if (!await page.locator('#gate').count()) break
  }
  await page.locator('canvas').first().waitFor({state:'visible'})
  await page.waitForTimeout(2000)
}

async function exercise(page, name, shot) {
  const tap = async (x, y) => {
    await page.touchscreen.tap(x, y)
    await page.waitForTimeout(650)
  }
  const afterResponse = async (pattern, action) => {
    const [req] = await Promise.all([page.waitForRequest(r => pattern.test(r.url())), action()])
    const res = await req.response()
    assert(res, new URL(req.url()).host + ' ' + req.failure()?.errorText)
    assert(res.ok(), name + ' HTTP ' + res.status())
    assert.equal(await res.finished(), null)
    if (name === 'sports') assert(Array.isArray((await res.json()).events), 'Invalid scoreboard')
    await page.waitForTimeout(800)
  }
  const active = page.locator('video[src],audio[src]').last()
  async function play(x, y, video) {
    await tap(x, y)
    await page.waitForFunction(video => [...document.querySelectorAll('video,audio')].some(m =>
      m.currentSrc && !m.paused && m.readyState >= 2 && m.currentTime > 0.7 && (!video || m.videoWidth)), video)
    const start = await active.evaluate(m => m.currentTime)
    await page.waitForTimeout(1100)
    const state = await active.evaluate(m => ({ time: m.currentTime, width: m.videoWidth, paused: m.paused, error: m.error?.code }))
    console.log(name, { start, ...state })
    assert(!state.error && !state.paused && state.time > start + 0.3)
    assert.equal(Boolean(state.width), video, 'Unexpected media type')
    await shot('playing')
    let pauseWorked = true
    if (!video) {
      // A transient NETWORK_NO_SOURCE used to leave the canvas showing a false failure.
      // The first tap must actually pause playback, not just make the controls appear.
      await tap(193, name === 'audio' ? 765 : 785)
      await shot('pause')
      pauseWorked = await active.evaluate(m => m.paused)
      if (pauseWorked) {
        // Scrub from the thumb, testing the actual GPUI touch path. A
        // cancelled drag should leave the recording and pause state alone.
        const input = await page.context().newCDPSession(page)
        const scrub = async (cancel) => {
          const point = (type, x) => input.send('Input.dispatchTouchEvent', {
            type: 'touch' + type,
            touchPoints: x === null ? [] : [{ x, y: name === 'audio' ? 687 : 706, id: 1 }]
          })
          await point('Start', 27)
          for (const x of [38, 54, 75, 95]) await point('Move', x)
          await point(cancel ? 'Cancel' : 'End', null)
          await page.waitForTimeout(450)
        }
        const position = () => active.evaluate(m => m.currentTime)
        const before = await position()
        await scrub(true)
        assert(Math.abs(await position() - before) < 1, 'Cancelled seek changed the playhead')
        await scrub(false)
        const moved = await position()
        assert(moved > before + 5 && await active.evaluate(m => m.paused), 'Touch seek while paused')
        await page.keyboard.press('ArrowLeft')
        await page.waitForTimeout(350)
        assert(Math.abs(await position() - (moved - 15)) < 1, 'Back 15 seconds')
        await page.keyboard.press('ArrowRight')
        await page.waitForTimeout(350)
        assert(Math.abs(await position() - (moved + 15)) < 1, 'Forward 30 seconds')
        await shot('scrub')
        await tap(193, name === 'audio' ? 765 : 785)
        assert(await active.evaluate(m => !m.paused), 'Resume did not restart playback')
      }
    }
    if (video) {
      const room = page.locator('#bf-room')
      const button = key => room.locator('.bar [data-key=' + key + ']')
      const ready = page.locator('#bf-room[data-ready][data-seated]')
      const decoder = await active.elementHandle()
      const before = await decoder.evaluate(v => [v.currentTime, v.currentSrc, v.videoWidth / v.videoHeight])
      const show = async () => {
        if (await room.evaluate(e => e.hasAttribute('data-idle'))) await tap(193, 319)
      }
      const hit = async key => {
        // A software renderer can take longer than the auto-hide interval
        // between hit testing and dispatch. Reopen only for control taps.
        const hidden = page.locator('#bf-room[data-idle]')
        await page.addLocatorHandler(hidden, () => page.touchscreen.tap(193, 319))
        try {
          await room.locator('[data-key=' + key + ']').tap()
        } finally {
          await page.removeLocatorHandler(hidden)
        }
      }
      await ready.waitFor({ timeout: 18000 })
      if (await room.evaluate(r => r.hasAttribute('data-glass'))) {
        const optics = await room.evaluate(r => {
          const controls = r.querySelectorAll('.head .group, .deck, .bar button')
          return {
            maps: r.querySelectorAll('feDisplacementMap').length,
            fills: [...new Set([...controls].filter(el => el.offsetWidth)
              .map(el => getComputedStyle(el).backgroundColor))],
          }
        })
        assert.deepEqual(optics.fills, ['rgba(0, 0, 0, 0)'], 'Player glass has a color fill')
        assert.equal(optics.maps, 2, 'Expected separate pill and deck refraction maps')
      }
      if (await page.evaluate(() => document.fullscreenEnabled && matchMedia('(any-pointer: coarse)').matches)) {
        assert(await decoder.evaluate(v => document.fullscreenElement === document.documentElement &&
          v.hasAttribute('data-tv-fullscreen')), 'Channel or movie tap lost its fullscreen activation')
      }
      const control = hit
      const choose = async (index, id) => {
        await hit('picture')
        const rooms = room.locator('.room-list button')
        assert.deepEqual(await rooms.allTextContents(),
          ['Den', 'Penthouse', 'Theater', 'Studio loft', 'Listening room'])
        await hit('room-' + index)
        await page.locator('#bf-room[data-interior="' + id + '"]').waitFor()
        assert.equal(await button('room-' + index).getAttribute('aria-pressed'), 'true')
        assert.equal(await button('picture').getAttribute('aria-expanded'), 'false')
        assert(await decoder.evaluate((v,src) => v.isConnected && v.currentSrc === src, before[1]))
      }
      assert(!await active.evaluate(m => m.controls), 'Unexpected browser controls in TV mode')
      const captions = m => Array.from(m.textTracks).filter(t => ['captions','subtitles'].includes(t.kind)).map(t => t.mode)
      const modes = await active.evaluate(captions)
      assert(!modes.includes('showing'), 'A new profile must start with captions off')
      console.log(name, 'broadcast caption tracks', modes.length)
      if (process.env.BLUEFIN_QA_ROOMS) {
        const driver=await room.locator('canvas').getAttribute('data-renderer')
        assert(['webgpu','webgl2'].includes(driver))
        const expected = name === 'live' ? 'Den' : 'Penthouse'
        assert.equal(await room.locator('.name').textContent(),expected)
        await page.waitForFunction(([m,t])=>!m.paused && m.currentTime>t+.35,[decoder,before[0]])
        // Freeze before the screenshot. On software adapters a capture
        // can take longer than the transport's auto-hide interval.
        await decoder.evaluate(m => m.pause())
        await show()
        await page.waitForTimeout(450)
        await shot('room')
        // Exercise real browser hit testing on the video, including when
        // the browser composites its own decoder behind the room canvas.
        const input = await page.context().newCDPSession(page)
        const fingers = async (type, ...xs) => {
          await input.send('Input.dispatchTouchEvent', {
            type: 'touch' + type,
            touchPoints: xs.map((x, id) => ({ x, y: 415, id: id + 1 }))
          })
          // Allow the browser to apply pointer capture and present the new
          // view before sending an independent touch through Playwright.
          await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => resolve())))
        }
        const offset = page.locator('#bf-room[data-offset]')
        const scenery = () => page.screenshot({clip: { x: 35, y: 170, width: 315, height: 120 }})
        const idle = () => room.evaluate(r => r.hasAttribute('data-idle'))
        // Synchronize to a complete fade. A screenshot can finish just as
        // the controls disappear, reversing the meaning of the next tap.
        await page.locator('#bf-room[data-idle]').waitFor()
        await tap(193, 319)
        assert(!await idle(), 'A tap should reveal the transport')
        await tap(193, 319)
        assert(await idle(), 'A tap should dismiss the transport')
        const front = await scenery()
        await fingers('Start', 195)
        for (const x of [220, 260, 310, 345]) await fingers('Move', x)
        await fingers('End')
        await offset.waitFor()
        await page.waitForTimeout(350)
        assert(!(await scenery()).equals(front), 'The room did not move behind the controls')
        assert(await idle(), 'Looking around must not summon the controls')
        await shot('pan')
        await hit('center')
        await offset.waitFor({state:'detached'})
        await fingers('Start', 200)
        await fingers('Move', 121)
        await fingers('Cancel')
        await offset.waitFor()
        await hit('center')
        await offset.waitFor({state:'detached'})
        await fingers('Start', 139, 251)
        await fingers('Move', 90, 300)
        await fingers('End')
        await offset.waitFor()
        await hit('center')
        await offset.waitFor({state:'detached'})
        await show()
        assert.equal(await room.locator('.name').textContent(),expected,'Dragging must only move the camera')
        assert.equal(await room.locator('[data-key=flat],[data-key=den],[data-key=oled],select[data-key=choose]').count(), 0)
        for (const [kind, interior] of [[0,0],[4,2],[1,3],[2,4],[10,5]]) {
          await choose(kind, interior)
          assert(await decoder.evaluate(v => v.paused))
          assert.equal(await button('led-level').inputValue(), '65')
        }
        assert.equal(await button('led').count(), 0)
        await hit('lighting')
        const brightness = button('led-level')
        const stamp = await decoder.evaluate(m => m.currentTime)
        // Measure the actual diffuser below the screen on the same decoded
        // frame. No video pixels, UI labels or moving transport are in this crop.
        const strip = async value => {
          await brightness.fill(value)
          await page.waitForTimeout(480)
          const png = await page.screenshot({scale:'css', clip:{x:28, y:535, width:80, height:26}})
          return page.evaluate(async base64 => {
            const bitmap = await createImageBitmap(new Blob([Uint8Array.from(atob(base64), c => c.charCodeAt(0))], {type:'image/png'}))
            const canvas = document.createElement('canvas')
            const {width, height} = bitmap
            canvas.width=width
            canvas.height=height
            const ctx=canvas.getContext('2d')
            ctx.drawImage(bitmap,0,0)
            bitmap.close()
            const pixels=ctx.getImageData(0,0,width,height).data
            return Array.from({length:height}, (_, y) => {
              let total=0
              for (let x=0; x<width; x++) {
                const i=(y*width+x)*4
                total+=Math.max(pixels[i],pixels[i+1],pixels[i+2])
              }
              return total/width
            })
          },png.toString('base64'))
        }
        const dim = await strip('1')
        const bright = await strip('89')
        const delta = Math.max(...bright.map((value, i) => value-dim[i]))
        console.log('OLED diffuser change', name, Math.round(delta))
        assert(delta > 14, 'Adjusting the video light did not illuminate the shelf')
        assert.equal(await room.locator('#room-lighting output').textContent(), '89%')
        assert.equal(await decoder.evaluate(m => m.currentTime), stamp)
        await hit('lighting')
        for (const [index, interior, level] of [[0,0,65],[1,3,65],[10,5,89]]) {
          await choose(index,interior)
          assert.equal(await brightness.inputValue(), String(level))
        }
        await hit('picture')
        await hit('match')
        await page.waitForFunction(n=>document.querySelector('#bf-room .name')?.textContent===n,expected)
        assert.equal(await room.locator('[data-key=match]').getAttribute('aria-pressed'),'true')
        await hit('play')
        await page.waitForFunction(m => !m.paused, decoder)
        const mode=await room.evaluate(r=>r.hasAttribute('data-composite')?'compositor':'texture')
        console.log('Room playback',name,driver,mode,expected)
      }
      if (process.env.BLUEFIN_QA_ROOMS) {
        for (const level of [12,65]) {
          const start = await decoder.evaluate(v => v.currentTime)
          await control('lighting')
          await button('led-level').fill(String(level))
          await control('lighting')
          await page.waitForFunction(([v,t]) => !v.paused && v.currentTime > t + .3, [decoder,start])
          await shot('glow-' + level)
        }
      }
      assert(await decoder.evaluate((v,src)=>v.isConnected && !v.paused && v.currentSrc===src,before[1]))
      if (name === 'live') {
        // Live playlists can add default tracks after the picture starts.
        // Supply a cue when today's broadcaster has no subtitle rendition.
        if (!modes.length) await active.evaluate(m => {
          const track = m.addTextTrack('captions', 'Test', 'en')
          track.addCue(new VTTCue(m.currentTime, m.currentTime + 30, 'Live caption'))
          track.mode = 'showing'
        })
        await page.waitForFunction(() => document.querySelector('video[data-cc-available]'))
        assert(!(await active.evaluate(captions)).includes('showing'))
        await control('cc')
        await page.waitForFunction(() => document.querySelector('video[data-cc-active]'))
        await page.waitForTimeout(400)
        assert.equal((await active.evaluate(captions)).filter(m => m === 'showing').length, 1)
        await shot('captions')
        assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.captions.v1')), 'on')
        await control('cc')
        await page.waitForFunction(() => !document.querySelector('video[data-cc-active]'))
        assert(!(await active.evaluate(captions)).includes('showing'))
        assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.captions.v1')), 'off')
      }
      if (name === 'video') {
        // Exercise WebKit's two orderings without replacing the playing decoder.
        await active.evaluate(m => {
          const source = m.currentSrc
          window.nativeVisits = 0
          Object.defineProperty(m, 'webkitEnterFullscreen', {configurable:true, value() {
            if (source !== m.currentSrc) throw Error('Changed decoder source')
            window.nativeVisits++
            m.dispatchEvent(new Event('webkitbeginfullscreen'))
          }})
        })
        for (const late of [false, true]) {
          await control('native')
          await page.waitForFunction(() => document.querySelector('video[data-native-player]'))
          await active.evaluate((m, late) => {
            if (!late) m.pause()
            m.dispatchEvent(new Event('webkitendfullscreen'))
            if (late) setTimeout(() => m.pause(), 40)
          }, late)
          await page.waitForTimeout(550)
          assert(await active.evaluate(m => !m.paused && !m.hasAttribute('data-native-player')))
        }
        assert.equal(await page.evaluate(() => window.nativeVisits), 2)
        // A void WebKit call can silently fail. The same decoder must
        // become usable above the canvas, with a way back to this room.
        await active.evaluate(m => Object.defineProperty(m,'webkitEnterFullscreen',{
          configurable:true,value(){}
        }))
        await control('native')
        const back = room.locator('[data-key=back-to-room]')
        await back.waitFor({state:'visible'})
        assert(await decoder.evaluate((m,src)=>m.controls && !m.paused && m.currentSrc===src &&
          document.elementFromPoint(innerWidth/2,innerHeight/2)===m,before[1]))
        await back.tap()
        await back.waitFor({state:'hidden'})
        assert(await room.isVisible())
        assert(await decoder.evaluate(m=>!m.paused && !m.controls && !m.hasAttribute('data-native-player')))
        await active.evaluate(m => {delete m.webkitEnterFullscreen})
        await control('play')
        await room.locator('[data-key=play][aria-label="Play"]').waitFor({state:'visible'})
        assert(await active.evaluate(m => m.paused))
        const position = () => active.evaluate(m => m.currentTime)
        const t = await position()
        if (await active.evaluate(m => Number.isFinite(m.duration) && m.duration > m.currentTime + 11)) {
          await control('forward')
          assert(Math.abs(await position() - t - 10) < 0.25)
          await control('rewind')
          assert(Math.abs(await position() - t) < 0.25)
        }
        const dock = await room.locator('#room-playback').boundingBox()
        assert(dock.y > 575 && dock.y + dock.height <= 844, 'Playback controls should clear the picture')
        assert(!await button('lines').isVisible())
        await choose(0,0)
        await control('view')
        await control('lines')
        const composited=await room.evaluate(r=>r.hasAttribute('data-composite'))
        if (!composited) await control('curve')
        await control('lighting')
        assert(!await button('lines').isVisible())
        assert(await button('color').isVisible())
        assert(!await button('near').isVisible())
        await control('lighting')
        assert(await active.evaluate(m => m.paused))
        await control('play')
        await page.waitForFunction(() => !document.querySelector('video[src]')?.paused)
        await control('expand')
        await page.waitForFunction(() => document.querySelector('video[data-tv-expanded]'))
        assert.equal(await button('expand').getAttribute('aria-pressed'), 'true')
        assert.equal(await button('expand').getAttribute('aria-label'), 'Exit full screen room')
        for (const [action, value] of [['lines','false'],['curve',String(composited)]]) {
          assert.equal(await button(action).getAttribute('aria-pressed'), value)
        }
        assert.notEqual(await page.evaluate(() => document.fullscreenElement?.tagName), 'VIDEO')
        await shot('expanded')
        await control('expand')
        await page.waitForFunction(() => !document.fullscreenElement && !document.querySelector('video[data-tv-expanded]'))
        assert.equal(await button('expand').getAttribute('aria-pressed'), 'false')
        assert(await decoder.evaluate((m,src) => m.currentSrc === src && !m.paused, before[1]))
        await page.waitForTimeout(500)
        if (!composited) {
          // Exercise the video-only fullscreen path with a real canvas
          // stream. Only WebKit's presentation events are simulated.
          await page.evaluate(() => {
            Object.defineProperty(document, 'fullscreenEnabled', {configurable:true,value:false})
            Object.defineProperty(document, 'webkitFullscreenEnabled', {configurable:true,value:false})
            Object.defineProperty(HTMLVideoElement.prototype, 'webkitEnterFullscreen', {
              configurable:true, value() {
                this.dispatchEvent(new Event('webkitbeginfullscreen'))
                this.dataset.entered = ''
              }
            })
          })
          await control('expand')
          const output = page.locator('#bf-room-output[data-entered]')
          await output.waitFor({state:'attached',timeout:7000})
          const track = await output.evaluateHandle(v => v.srcObject.getVideoTracks()[0])
          assert(await output.evaluate(v => v.videoWidth > 0 && v.muted &&
            v.srcObject.getAudioTracks().length === 0 && v.srcObject.active))
          await output.evaluate(v => v.dispatchEvent(new Event('webkitendfullscreen')))
          await output.waitFor({state:'detached'})
          assert.equal(await track.evaluate(t => t.readyState), 'ended')
          assert(await decoder.evaluate((m,src) => m.currentSrc === src && !m.paused, before[1]))
          await page.evaluate(() => {
            delete document.fullscreenEnabled
            delete document.webkitFullscreenEnabled
            delete HTMLVideoElement.prototype.webkitEnterFullscreen
          })
        }
      }
      // Exercise the extended canvas used behind mobile browser chrome.
      // A fixed video would drift down by exactly the document scroll.
      const bounds = await room.locator('canvas').boundingBox()
      await page.evaluate(() => {
        const css = document.styleSheets[0]
        for (const rule of [
          'html body { height: auto; overflow: visible }',
          'html body > canvas { height: calc(100lvh + 136px) !important }'
        ]) css.insertRule(rule, css.cssRules.length)
        window.scrollTo(0, 68)
        window.dispatchEvent(new Event('resize'))
      })
      await page.waitForTimeout(500)
      assert.equal(await page.evaluate(() => scrollY), 68)
      const after = await room.locator('canvas').boundingBox()
      if (await active.evaluate(m => !m.dataset.bluefinSurface)) {
        assert(Math.abs(bounds.y - after.y) <= 2, 'Picture shifted away from the bezel')
      }
      await shot('extended')
      await show()
      const lower = button('collapse')
      assert(await button('minimize').isVisible() && await lower.isVisible())
      assert.equal(await lower.getAttribute('aria-label'), 'Minimize to mini player')
      const arrow = await lower.boundingBox()
      assert(arrow.y > 600 && arrow.width >= 44 && arrow.height >= 44)
      await control(name === 'video' ? 'collapse' : 'minimize')
      await page.waitForFunction(v => {
        const box = v.getBoundingClientRect()
        return !document.querySelector('#bf-room') && box.width === 80 && box.height === 45 &&
          Math.abs(box.y - 706) <= 1 && Math.abs(box.x - 18) <= 1
      }, decoder)
    } else {
      await tap(44, 32)
    }
    if (video) {
      // Minimize keeps the same stream running. Only the explicit close stops it.
      const preview = await active.boundingBox()
      assert(preview && Math.abs(preview.x - 18) <= 1 && Math.abs(preview.y - 706) <= 1)
      assert.equal(preview.width, 80)
      assert.equal(preview.height, 45)
      await shot('mini')
      await page.waitForTimeout(550)
      assert(await active.evaluate((m, t) => !m.paused && m.currentTime > t, state.time))
      await tap(350, 728)
    }
    await page.waitForFunction(() => ![...document.querySelectorAll('video,audio')].some(m => m.currentSrc))
    await shot('back')
    assert(pauseWorked, 'First Pause tap did not pause playing audio')
  }

  if (name === 'radio') {
    // Generate a left-only test signal and intercept the directory and
    // broadcast locally. No station or microphone is needed for this test.
    const rate = 24000
    const wave = Buffer.alloc(44 + rate * 4 * (process.env.BLUEFIN_QA_ROOMS ? 180 : 24))
    wave.write('RIFF')
    wave.writeUInt32LE(wave.length - 8, 4)
    wave.write('WAVEfmt ', 8)
    wave.writeUInt32LE(16, 16)
    wave.writeUInt16LE(1, 20)
    wave.writeUInt16LE(2, 22)
    wave.writeUInt32LE(rate, 24)
    wave.writeUInt32LE(rate * 4, 28)
    wave.writeUInt16LE(4, 32)
    wave.writeUInt16LE(16, 34)
    wave.write('data', 36)
    wave.writeUInt32LE(wave.length - 44, 40)
    for (let i = 44; i < wave.length; i += 4) {
      wave.writeInt16LE(Math.round(14418 * Math.sin((i - 44) * Math.PI * 440 / (2 * rate))), i)
    }
    const headers = { 'Access-Control-Allow-Origin': '*' }
    await page.route(/https:\/\/[^/]*radio-browser\.info\//, route => {
      const am = new URL(route.request().url()).searchParams.get('name') === 'AM'
      return route.fulfill({ headers, json: Array.from({ length: 8 }, (_, i) => ({
        stationuuid: '595687e1-9fa0-49d7-8cb7-d6ed63f6d8' + (am ? 'c' : 'b') + i,
        name: am ? 'AM ' + (750 + 10 * i) : 'Test ' + (94.5 + i) + ' FM',
        url_resolved: 'https://stream.example.org/' + (am ? 'am' : 'fm') + i + '.mp3',
        codec: 'MP3', lastcheckok: 1, countrycode: 'US'
      })) })
    })
    // Keep a supported directory format but substitute lossless PCM for measurement.
    await page.route('https://stream.example.org/**', route =>
      route.fulfill({ body: wave, contentType: 'audio/wav', headers }))
    // Emulate a read-only element volume. Measure the actual signal arriving
    // at the destination independently of Bluefin's two meter taps.
    await page.evaluate(() => {
      Object.defineProperty(HTMLMediaElement.prototype, 'volume', { get: () => 1, set() {} })
      const connect = AudioNode.prototype.connect
      AudioNode.prototype.connect = function (dest, ...args) {
        if (this instanceof GainNode && dest instanceof AudioDestinationNode) {
          const tap = this.context.createAnalyser()
          connect.call(this, tap)
          window.outputLevel = () => {
            const samples = new Float32Array(tap.fftSize)
            tap.getFloatTimeDomainData(samples)
            return Math.sqrt(samples.reduce((sum, x) => sum + x * x, 0) / samples.length)
          }
        }
        return connect.call(this, dest, ...args)
      }
    })
    const session = await page.context().newCDPSession(page)
    const drag = async (x, y, dy) => {
      for (let i = 0; i <= 15; i++) {
        await session.send('Input.dispatchTouchEvent', {
          type: i ? 'touchMove' : 'touchStart', touchPoints: [{ x, y: y + dy * i / 15, id: 3 }]
        })
        await page.waitForTimeout(20)
      }
      await session.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] })
      await page.waitForTimeout(650)
    }
    await tap(336, 801)
    await drag(185, 638, -395)
    await tap(127, 544)
    await page.waitForTimeout(1750)
    await tap(95, 295)
    await page.waitForFunction(() => window.outputLevel?.() > 0.12)
    const level = () => page.evaluate(() => window.outputLevel())
    const full = await level()
    const room=page.locator('#bf-room[data-ready]')
    await room.waitFor({timeout:45000})
    const change=async k=>room.locator('[data-key='+k+']').evaluate(b=>b.click())
    if (process.env.BLUEFIN_QA_ROOMS) {
      const styles=new Set()
      for(const i of [0,3,1,2,9]){
        if (await room.locator('[data-key=picture]').getAttribute('aria-expanded')!=='true') await change('picture')
        assert.equal(await room.locator('.room-list button').count(),5)
        await change('room-'+i)
        await page.waitForFunction(i=>document.querySelector('#bf-room [data-key=room-'+i+']')?.getAttribute('aria-pressed')==='true',i)
        const name=await room.locator('.name').textContent()
        styles.add(name)
        assert.equal(await room.locator('[data-key=receiver]').evaluate(b=>b.hidden),i===1)
        await page.waitForTimeout(1300)
        await room.evaluate(e=>e.setAttribute('data-idle',''))
        await page.waitForTimeout(640)
        await shot('radio-room-'+i)
        if (i === 0) {
          // Operate the two-way gain control on the Den's physical faceplate.
          await drag(303, 447, 72)
          assert(Math.abs((await level()) / full - .5) < .04, '3D volume control did not attenuate the audio')
          await drag(303, 447, -72)
          assert(Math.abs((await level()) / full - 1) < .04, '3D volume control did not restore the audio')
        }
        assert(await level()>0.001,'Radio stopped during a room change')
      }
      assert.equal(styles.size,5)
    }
    await change('close')
    await room.waitFor({state:'detached'})
    await page.waitForTimeout(500)
    assert(await level()>0.001,'Radio stopped leaving room')
    await shot('radio')
    await tap(295, 762) // Disable the VU meters.
    await drag(93, 506, 72)
    assert(Math.abs((await level()) / full - 0.5) < 0.03, 'Volume did not halve with meters off')
    await tap(93, 506)
    assert(await level() < 0.001, 'Mute did not silence the output')
    await tap(93, 506)
    await tap(295, 762)
    assert(Math.abs((await level()) / full - 0.5) < 0.03, 'Unmute lost the gain setting')
    await shot('restored')
    return
  }

  if (name === 'discovery') {
    for (const [x, kind, property] of [[127, 'film', 'P4947'], [206, 'television', 'P4983']]) {
      const pageOf = async (offset, action) => {
        const [req] = await Promise.all([page.waitForRequest(req => {
          const u = new URL(req.url())
          return u.hostname === 'en.wikipedia.org' && u.searchParams.get('gsrsearch') === 'hastemplate:"Infobox '+kind+'"' &&
            u.searchParams.get('gsroffset') === String(offset)
        }), action()])
        assert(!req.headers().cookie && !req.headers().authorization && !req.headers().referer)
        const res = await req.response()
        assert(res?.ok())
        const body = await res.json()
        assert(body.query.pages.length > 0)
        await page.waitForTimeout(1300)
      }
      await pageOf(0, () => tap(x,800))
      await page.mouse.move(210,645)
      await page.mouse.wheel(0,362)
      await page.waitForTimeout(850)
      await shot(kind)
      const [lookup] = await Promise.all([page.waitForRequest(req => {
        const u = new URL(req.url())
        return u.hostname === 'query.wikidata.org' && u.searchParams.get('query')?.includes('wdt:'+property)
      }), tap(85,295)])
      assert(!lookup.headers().cookie && !lookup.headers().authorization && !lookup.headers().referer)
      const response = await lookup.response()
      assert(response?.ok())
      const ids = (await response.json()).results.bindings
      assert(ids.some(row => row.property.value.endsWith('/'+property) && /^[1-9][0-9]*$/.test(row.id.value)))
      await page.waitForTimeout(1200)
      await shot(kind + '-availability')
      await page.keyboard.press('Escape')
      await page.waitForTimeout(750)
      await pageOf(24, () => tap(80,kind === "television" ? 347 : 444))
      await shot(kind + '-more')
    }
    return
  }

  if (name === 'browse') {
    const input = page.locator('textarea').first()
    const mode = async value => page.waitForFunction(expect =>
      document.querySelector('textarea')?.getAttribute('inputmode') === expect, value, {timeout:4000})
    // Enter via the header magnifier. No keyboard should cover a category.
    await tap(239, 35)
    await input.waitFor({state:'attached'})
    await mode('none')
    await shot('categories')
    await tap(105, 92)
    await mode('text')
    await page.setViewportSize({width:402, height:382})
    await page.waitForTimeout(650)
    await shot('keyboard')
    await page.keyboard.type('Sintel')
    await page.waitForTimeout(500)
    await shot('typed')
    await tap(350, 34)
    await mode('none')
    await shot('done')
    await page.setViewportSize({width:390, height:844})
    await page.waitForTimeout(500)
    await tap(345, 94)
    await mode('text')
    await page.keyboard.press('Escape')
    await mode('none')
    await afterResponse(/iptv-org\.github\.io\/api\/streams\.json/, () => tap(295, 389))
    return shot('channels')
  }
  if (name === 'live') {
    await afterResponse(/iptv-org\.github\.io\/api\/streams\.json/, () => tap(265, 798))
    await tap(113, 85)
    await page.keyboard.type('Estrella')
    await page.waitForTimeout(1200)
    await shot('guide')
    return play(210, 193, true)
  }
  await tap(338, 803)
  if (name === 'sports') {
    await afterResponse(/\/hockey\/nhl\/scoreboard\?/, () => tap(117, 460))
    await shot('nhl')
    await afterResponse(/\/basketball\/nba\/scoreboard\?/, () => tap(173, 32))
    await shot('nba')
    await afterResponse(/\/basketball\/nba\/scoreboard\?/, () => tap(40, 85))
    return shot('previous')
  }
  if (name === 'books' || name === 'audio') {
    await afterResponse(/archive\.org\/advancedsearch\.php/, () => tap(120, name === 'books' ? 518 : 584))
    if (name === 'audio') {
      await afterResponse(/archive\.org\/metadata\//, () => tap(105, 550))
      await shot('chapters')
      return play(333, 220, false)
    }
    await afterResponse(/\.txt(?:\?|$)/, () => tap(136, 550))
    const body = () => page.screenshot({clip:{x:20,y:65,width:350,height:675}})
    await shot('cover')
    const input = await page.context().newCDPSession(page)
    const fingers = (type, points) => input.send('Input.dispatchTouchEvent', {
      type: 'touch'+type, touchPoints: points.map((x,id) => ({ x, y:375, id }))
    })
    const gesture = async (start, end, cancel = false) => {
      await fingers('Start', start)
      for (let i=1; i<=5; ++i) await fingers('Move', start.map((x,j) => x+(end[j]-x)*i/5))
      await fingers(cancel?'Cancel':'End', [])
      await page.waitForTimeout(650)
    }
    await gesture([300],[60])
    await shot('read')
    const one = await body()
    await tap(331, 810)
    await shot('next')
    const two = await body()
    assert(!two.equals(one), 'Next did not change the text')
    await tap(55, 810)
    assert((await body()).equals(one), 'Prev did not restore the first page')
    await gesture([300],[100],true)
    assert((await body()).equals(one), 'Cancelled swipe turned the page')
    await gesture([135,245],[104,276])
    const zoomed = await body()
    await shot('zoom')
    assert(!zoomed.equals(one), 'Pinch did not resize the page')
    await gesture([104,276],[135,245])
    assert((await body()).equals(one), 'Reverse pinch lost the reading position')
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await gesture([310],[80])
    assert((await body()).equals(two), 'Reduced motion forward swipe skipped a page')
    await gesture([80],[310])
    assert((await body()).equals(one), 'Reduced motion backward swipe lost the page')
    await tap(62, 32)
    assert(!(await body()).equals(one), 'Library did not exit the reader')
    return shot('back')
  }
  await page.mouse.move(193, 541)
  await page.mouse.wheel(0, 580)
  await page.waitForTimeout(800)
  await tap(128, 482)
  const video = name === 'video'
  await (video ? tap(102, 546) : tap(232, 750))
  await page.waitForTimeout(650)
  await shot('episodes')
  await play(140, video ? 259 : 234, video)
  await tap(51, video ? 259 : 234)
  await shot('discover')
}

const choices = ['browse','discovery','books','audio','podcasts','video','live','sports','radio']
const runs = process.argv.length > 3 ? process.argv.slice(3) : choices
assert(runs.every(n => choices.includes(n)), 'Unknown media category')
const browser = await chromium.launch({args:[
  ...(live && process.env.BLUEFIN_EDGE_IP ? ['--host-resolver-rules=MAP bluefin.mov ' + process.env.BLUEFIN_EDGE_IP] : []),
  '--enable-unsafe-swiftshader','--use-gl=angle',process.env.BLUEFIN_QA_VULKAN?'--use-angle=vulkan':'--use-angle=swiftshader','--enable-webgl',
  '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface'
]})
try {
  for (const name of runs) {
    const context = await browser.newContext({serviceWorkers:'block', viewport:{width:390,height:844}, isMobile:true, hasTouch:true, colorScheme:'dark'})
    const page = await context.newPage()
    page.setDefaultTimeout(12000)
    const errors = []
    page.on('pageerror', err => errors.push(err.message))
    const shot = async label => {
      if (capture) await page.screenshot({path:join(capture, 'media-check-' + name + '-' + label + '.png'), scale:'css'})
    }
    try {
      await openApp(page)
      // These paths assert the room controls. Automatic mode intentionally
      // chooses direct playback on software renderers and constrained links.
      if (['video','live','radio'].includes(name)) {
        await page.evaluate(() => bluefinPreferences.setItem('bluefin.gpui.rooms', 'on'))
      }
      await exercise(page, name, shot)
      assert.deepEqual(errors, [])
      console.log('PASS', name)
    } catch (err) {
      await shot('failure').catch(() => {})
      console.error('FAIL', name, err.message, errors)
      process.exitCode = 1
    } finally { await context.close() }
  }
} finally { await browser.close() }
