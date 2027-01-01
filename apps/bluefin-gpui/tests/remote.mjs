// Two isolated browsers, real WebCodecs, generated pixels and local
// message delivery. No live relay, real desktop, provider accounts or gateway needed.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const engine = process.argv[2] || 'chromium'
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
const module = readFileSync(process.argv[3] ? resolve(process.argv[3]) : new URL('../remote.js', import.meta.url))
const testOrigin = 'https://bluefin.home.example.org'
const desk = 'https://desk.home.example.org'
const stream = desk + '/stream.html?hostId=3000000001&appId=42'
const errors = [], requests = []

async function fixture(native = false) {
  const origin = native ? 'https://bluefin.mov' : testOrigin
  const page = await browser.newPage({ hasTouch:true, reducedMotion: 'reduce', viewport: {width:390, height:760} })
  page.setDefaultTimeout(6000)
  page.on('pageerror', e => errors.push(e.message))
  await page.route('**/*', route => {
    const url = route.request().url()
    if (url === origin + '/') return route.fulfill({ contentType:'text/html', body:'<!doctype html><title>Bluefin</title><body></body>' })
    if (url === origin + '/remote.js') return route.fulfill({ contentType:'text/javascript', body:module })
    requests.push(url)
    if (url !== stream) return route.abort()
    assert.equal(route.request().headers().referer, undefined)
    return route.fulfill({ contentType:'text/html', body:'<button>Desktop</button>' })
  })
  await page.goto(origin)
  await page.evaluate(async () => {
    const { openRemote } = await import('/remote.js')
    const meta = document.createElement('meta')
    meta.name = 'bluefin-moonlight'
    document.head.append(meta)
    window.calls = []
    window.stopped = 0
    window.bluefinRemote = {active:true}
    window.previewPaints = 0
    window.openPanel = (hosted = false, url = '', review = null, mode = url || review ? 'gateway' : 'view') => {
      meta.content = url
      return openRemote(mode === 'gateway' ? null : event => {
        window.eventLink = event
        window.wakes = 0
        window.readyLink = (intent = 'preview') => event('ready', intent, () => { window.wakes++ }, () => !window.retired)
        calls.push(mode)
        return () => { window.stopped++ }
      }, hosted, review, mode, 'a1b2c3d4'.repeat(16), mode === 'share' ? () => {
        window.previewPaints++
        if (window.previewStream?.active) window.redraw?.('#1dddaa')
      } : null)
    }
    window.RTCPeerConnection = class extends RTCPeerConnection {
      constructor(options) {
        super(options)
        window.peer = this
      }
    }
    window.picks = 0
    Object.defineProperty(navigator.mediaDevices, 'getDisplayMedia', { configurable:true, value: async options => {
      window.picks++
      window.options = options
      if (window.deny) throw new DOMException('Denied', 'NotAllowedError')
      const canvas = document.createElement('canvas')
      canvas.width = 320
      canvas.height = 180
      const ctx = canvas.getContext('2d')
      window.surface = canvas.captureStream(30)
      if (options.audio) {
        window.audio = new AudioContext({sampleRate:48000})
        surface.addTrack(audio.createMediaStreamDestination().stream.getAudioTracks()[0])
      }
      const timer = setInterval(() => {
        if (!surface.active) return clearInterval(timer)
        ctx.fillStyle = '#1dddaa'
        ctx.fillRect(0, 0, 320, 180)
      }, 33)
      if (window.defer) await new Promise(resolve => { window.release = resolve })
      return window.surface
    }})
  })
  return page
}
function click(page, name) {
  return page.getByRole('button', { name, exact:true }).click()
}
async function pair(page) {
  assert(await page.evaluate(() => openPanel(false, '', null, 'share')))
  assert.deepEqual(await page.evaluate(() => calls), ['share'])
  assert.equal(await page.locator('input, video').count(), 0)
  await page.evaluate(() => readyLink())
  assert.equal(await page.evaluate(() => picks), 0)
}
function pollAfterDeadline(page) {
  return page.evaluate(() => {
    const now = Date.now
    Date.now = () => now() + 31000
    try { return eventLink('poll') } finally { Date.now = now }
  })
}
// Emulate just the ordered callbacks. The static two-profile test runs the
// compiled Rust transport, admission policy and revocation over actual iroh.
async function drain(from, to, allowVideo = true) {
  const batch = await from.evaluate(() => {
    const frames = []
    for (let i = 0; i < 32; i++) {
      const bytes = eventLink('poll', '')
      if (!bytes) return null
      if (!bytes.length) break
      frames.push([...bytes])
    }
    return frames
  })
  if (!batch) {
    await to.evaluate(() => eventLink('ended', ''))
    return false
  }
  for (const frame of batch) {
    if (!allowVideo && frame[0] === 2) continue
    assert.equal(await to.evaluate(bytes => eventLink('media', new Uint8Array(bytes)), frame), true)
  }
  return true
}
async function exchange(from, to, allowVideo = true) {
  await from.waitForFunction(() => wakes > 0)
  for (let n = 0; n < 120; ++n) {
    assert(await drain(from, to, allowVideo))
    assert(await drain(to, from))
    if (await to.evaluate(allowVideo => {
      const video = document.querySelector('video')
      return allowVideo ? video?.currentTime > .1 || document.querySelector('#bf-remote.wide canvas')?.width === 320 : video?.srcObject.getAudioTracks().length === 1
    }, allowVideo)) break
    await from.waitForTimeout(20)
  }
  for (const page of [from, to]) assert.equal(await page.evaluate(() => !!window.peer), false)
}
async function controlsOnly() {
  const client = await fixture(), host = await fixture()
  const supported = await client.evaluate(async () => (await import('/remote.js')).canPreview())
  if (engine === 'chromium') assert.equal(supported, true)
  const intent = await client.evaluate(async () => {
    const {canPreview} = await import('/remote.js')
    window.VideoDecoder = class {
      static async isConfigSupported({codec}) { return {supported:codec !== 'vp8'} }
    }
    openPanel()
    const intent = await canPreview() ? 'preview' : ''
    readyLink(intent)
    return intent
  })
  assert.equal(intent, '')
  await host.evaluate(intent => { openPanel(false, '', null, 'share'); readyLink(intent) }, intent)
  await client.getByText('This browser supports Bluefin controls only.').waitFor()
  await host.getByText('The other device supports Bluefin controls only.').waitFor()
  assert.equal(await host.getByRole('button', {name:/preview|screen/i}).count(), 0)
  assert(await client.getByRole('button', {name:'Music'}).isDisabled())
  assert.deepEqual(await client.evaluate(() => [eventLink('media', Uint8Array.of(10,2)),
    eventLink('media', Uint8Array.of(1,0)), picks]), [false,false,0])
  await click(host, 'Allow Bluefin controls')
  assert(await drain(host, client))
  await click(client, 'Music')
  assert.deepEqual(await client.evaluate(() => [...eventLink('poll','')]), [6,4])
  assert.deepEqual(await host.evaluate(() => [picks, !!window.surface]), [0,false])
  for (const page of [client, host]) {
    await click(page, 'Disconnect')
    await page.close()
  }
}

async function preparePreview(host, width, height) {
  await host.evaluate(([width, height]) => {
    const canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    document.body.append(canvas)
    const capture = canvas.captureStream.bind(canvas)
    canvas.captureStream = (...args) => {
      window.previewArgs = args
      return window.previewStream = capture(...args)
    }
    window.redraw = color => {
      const ctx = canvas.getContext('2d')
      ctx.fillStyle = color
      ctx.fillRect(0, 0, canvas.width, canvas.height)
    }
    redraw('#1dddaa')
    openPanel(false, '', null, 'share')
    readyLink('preview')
  }, [width,height])
}

async function appPreview(saveData = false) {
  // An app preview is a separate grant. Exercise real capture, VP8 scaling
  // and drawing between a desktop-sized host and a touch viewer.
  const appHost = await fixture(), phone = await fixture()
  await appHost.setViewportSize({width:1440, height:900})
  await preparePreview(appHost, 1920, 1080)
  await phone.evaluate(() => {
    window.bluefinPreferences = {getItem:k => k.includes('.alias.') ? 'Studio PC' : null}
    openPanel()
    readyLink('preview')
  })
  const movies = phone.getByRole('button', {name:'Movies'})
  assert(await movies.isDisabled())
  await phone.getByText(/Choose “Allow Bluefin controls”/).waitFor()
  for (const name of ['Allow Bluefin controls', 'Show Bluefin preview']) {
    await appHost.getByRole('button', {name}).evaluate(el => el.click())
  }
  assert.equal(await appHost.evaluate(() => window.previewArgs), undefined)
  assert.equal(await appHost.evaluate(() => previewPaints), 0)
  assert.deepEqual(await appHost.evaluate(() => [wakes, !!window.previewStream, picks]), [0,false,0])
  const quality = appHost.getByRole('checkbox',{name:'Use less data for the preview'})
  assert.equal(await quality.isChecked(), false)
  if (saveData) await quality.check()
  await click(appHost, 'Show Bluefin preview')
  assert(await quality.isDisabled())
  assert.deepEqual(await appHost.evaluate(() => window.previewArgs), [])
  assert.equal(await appHost.evaluate(() => previewPaints), 1)
  await appHost.waitForFunction(() => wakes >= 2)
  assert(await drain(appHost, phone))
  await phone.getByText('Live Bluefin preview', {exact:true}).waitFor()
  assert.deepEqual(await phone.evaluate(() => {
    const canvas = window.feed = document.querySelector('canvas.feed')
    const pixel = canvas.getContext('2d').getImageData(20,20,1,1).data
    return [canvas.width, canvas.height, pixel[1] > 185 && pixel[0] < 60, picks]
  }), saveData ? [1024,576,true,0] : [1920,1080,true,0])
  for (const [width,height] of [[320,568],[568,320],[844,390],[390,760]]) {
    await phone.setViewportSize({width,height})
    assert(await phone.locator('#bf-remote').evaluate(panel => {
      const feed = panel.querySelector('canvas.feed').getBoundingClientRect()
      const keys = panel.querySelector('.app-buttons').getBoundingClientRect()
      return panel.scrollWidth <= panel.clientWidth && panel.scrollHeight <= panel.clientHeight &&
        feed.width > 0 && feed.height > 0 && (feed.bottom <= keys.top || feed.right <= keys.left)
    }), 'Preview and controls must fit at ' + width + 'x' + height)
  }
  assert(await movies.isDisabled())
  assert(await drain(phone, appHost))
  await appHost.getByText('Bluefin preview on', {exact:true}).waitFor()
  await click(appHost, 'Allow Bluefin controls')
  assert(await drain(appHost, phone))
  await movies.tap()
  assert.deepEqual(await phone.evaluate(() => [...eventLink('poll','')]), [6,2])
  await appHost.evaluate(() => eventLink('applied', 2))
  assert(await drain(appHost, phone))
  await phone.getByText('Sent to Bluefin • Movies', {exact:true}).waitFor()
  assert.equal(await appHost.evaluate(() => picks), 0)
  // A queued app frame must not delay or survive a switch to the desktop.
  await appHost.evaluate(() => { window.previous = wakes; redraw('#bb4400') })
  await appHost.waitForFunction(() => wakes > previous)
  await click(appHost, 'Choose a screen')
  assert.deepEqual(await appHost.evaluate(() => [previewStream.active, picks, [...eventLink('poll','')]]),
    [false,1,[1,0]])
  assert(await phone.evaluate(() => eventLink('media', Uint8Array.of(1,0))))
  assert.deepEqual(await phone.evaluate(() => [feed.isConnected, feed.width, feed.height]), [false,0,0])
  await exchange(appHost, phone)
  await phone.getByText('View only • Bluefin Connect', {exact:true}).waitFor()
  for (const page of [appHost, phone]) {
    await page.evaluate(() => window.dispatchEvent(new Event('bluefin-lock')))
    assert.equal(await page.evaluate(() => stopped), 1)
    await page.close()
  }
}

async function previewRecovery() {
  // No canvas and no decoder output are both recoverable. Neither permits
  // a desktop picker, an implicit control grant or more preview traffic.
  const missing = await fixture()
  await missing.evaluate(() => { openPanel(false, '', null, 'share'); readyLink('preview') })
  await click(missing, 'Show Bluefin preview')
  await missing.getByText('Bluefin preview unavailable').waitFor()
  assert.deepEqual(await missing.evaluate(() => [wakes, picks, stopped]), [0,0,0])
  await click(missing, 'Allow Bluefin controls')
  assert.deepEqual(await missing.evaluate(() => [...eventLink('poll','')]), [10,1])
  await click(missing, 'Disconnect')
  await missing.close()

  const silent = await fixture(), stalled = await fixture()
  await silent.clock.install()
  await stalled.clock.install()
  await preparePreview(silent, 320, 180)
  await stalled.evaluate(() => { openPanel(); readyLink('preview') })
  await click(silent, 'Show Bluefin preview')
  await silent.evaluate(() => redraw('#1dddaa'))
  await silent.waitForFunction(() => wakes >= 2)
  const [grant, late] = await silent.evaluate(() => [[...eventLink('poll','')], [...eventLink('poll','')]])
  assert.deepEqual(grant, [10,2])
  assert.equal(late[0], 9)
  const deliver = bytes => stalled.evaluate(b => eventLink('media', new Uint8Array(b)), bytes)
  assert.equal(await deliver(late), false)
  assert(await deliver(grant))
  await silent.clock.fastForward(16000)
  await stalled.clock.fastForward(16000)
  assert.deepEqual(await silent.evaluate(() => [previewStream.active, picks, stopped, [...eventLink('poll','')]]),
    [false,0,0,[]])
  await stalled.getByText('Bluefin preview unavailable').waitFor()
  assert(await deliver(late))
  assert.deepEqual(await stalled.evaluate(() => [wakes, picks, stopped]), [0,0,0])
  await click(silent, 'Allow Bluefin controls')
  assert(await drain(silent, stalled))
  await click(stalled, 'Home')
  assert.deepEqual(await stalled.evaluate(() => [...eventLink('poll','')]), [6,1])
  await click(stalled, 'Disconnect')
  await silent.evaluate(() => eventLink('ended',''))
  await silent.close()
  // A fresh request cannot inherit the previous grants. A decoder failure
  // must not keep replenishing the host's capture window with unseen frames.
  await stalled.evaluate(() => {
    window.VideoDecoder = class { constructor() { throw Error('Unavailable') } }
    openPanel()
    readyLink('preview')
  })
  assert(await stalled.getByRole('button', {name:'Home'}).isDisabled())
  assert(await deliver(grant))
  assert(await deliver(late))
  await stalled.getByText('Bluefin preview unavailable').waitFor()
  assert(await deliver(late))
  assert.deepEqual(await stalled.evaluate(() => [wakes, picks, stopped, [...eventLink('poll','')]]), [0,0,1,[]])
  await click(stalled, 'Disconnect')
  await stalled.close()
}

try {
  await controlsOnly()
  const receiver = await fixture()
  assert.deepEqual(await receiver.evaluate(async () => {
    const {canReceiveRequest,canApplyRemoteCommand} = await import('/remote.js')
    const gate = document.createElement('div')
    gate.id = 'gate'
    document.body.append(gate)
    const locked = canReceiveRequest()
    gate.remove()
    const unlocked = canReceiveRequest()
    openPanel(false, '', null, 'share')
    readyLink()
    const now = Date.now
    Date.now = () => now() + 172800000
    const ready = canApplyRemoteCommand()
    eventLink('declined', 5)
    const reply = [...eventLink('poll', '')]
    Date.now = now
    const old = eventLink
    eventLink('ended', '')
    const retired = !canApplyRemoteCommand() && canReceiveRequest()
    openPanel(false, '', null, 'share')
    readyLink()
    old('applied', 2)
    const stale = [...eventLink('poll', '')]
    eventLink('ended', '')
    return [locked, unlocked, ready, reply, retired, stale, picks, stopped]
  }), [false, true, true, [8,5], true, [], 0, 2])
  await receiver.close()
  const denied = await fixture()
  assert.deepEqual(await denied.evaluate(() => {
    bluefinRemote.active = false
    return [openPanel(), openPanel(false, '', null, 'share'), calls]
  }), [false, false, []])
  if (engine === 'chromium') {
  assert(await denied.evaluate(() => {
    bluefinRemote.active = true
    return openPanel(false, '', null, 'share')
  }))
  await denied.evaluate(() => eventLink('denied', ''))
  assert(await denied.getByText(/same personal passkey/).isVisible())
  assert.deepEqual(await denied.evaluate(() => [picks, stopped, !!window.peer]), [0, 1, false])
  } else {
    assert(await denied.evaluate(() => {
      bluefinRemote.active = true
      return openPanel()
    }))
    await denied.evaluate(() => readyLink())
    assert(await denied.getByRole('button', {name:'Movies'}).isDisabled())
    assert(await denied.evaluate(() => eventLink('media', Uint8Array.of(10,1))))
    await click(denied, 'Movies')
    assert.deepEqual(await denied.evaluate(() => [...eventLink('poll','')]), [6,2])
    assert.equal(await denied.evaluate(() => picks),0)
  }
  await denied.close()
  const viewer = await fixture()
  for (const [hosted, url] of [
    [false, stream], [true, stream + '&token=test'], [true, stream + '#x'],
    [true, stream.replace(desk, testOrigin)], [true, stream.replace('https:', 'http:')],
    [true, stream.replace('desk.', 'login@desk.')], [true, stream.replace('example.org', 'other.org')],
    [true, stream.replace('42', '4294967296')], [true, stream.replace('stream.html', 'login.html')],
  ]) {
    assert.equal(await viewer.evaluate(([hosted, url]) => openPanel(hosted, url), [hosted,url]), false)
    assert.equal(await viewer.getByText(/Moonlight/).count(), 0)
  }
  assert(await viewer.evaluate(url => openPanel(true, url), stream))
  assert.equal(await viewer.evaluate(() => openPanel()), false)
  assert.deepEqual(requests, [])
  await click(viewer, 'Connect to desktop')
  await viewer.frameLocator('iframe').getByRole('button', {name:'Desktop'}).waitFor()
  const frame = viewer.locator('iframe')
  assert.equal(await frame.getAttribute('sandbox'), 'allow-scripts allow-same-origin allow-pointer-lock')
  assert.match(await frame.getAttribute('allow'), /display-capture 'none'/)
  assert.deepEqual(requests, [stream])
  await viewer.evaluate(() => window.dispatchEvent(new Event('bluefin-retire-media')))
  assert.equal(await frame.count(), 0)

  // The compiled site tests use the Rust validator. This fixture isolates
  // the DOM lifecycle using the same one-shot approval contract.
  await viewer.evaluate(({stream, desk}) => {
    let pending = 0, generation = 0
    window.manualReview = (value, ticket) => {
      if (ticket === 0) {
        pending = value === stream ? ++generation : 0
        return pending ? [pending, desk] : null
      }
      const valid = pending === ticket && value === desk
      pending = 0
      return valid ? stream : ''
    }
  }, {stream, desk})
  assert(await viewer.evaluate(() => openPanel(false, '', manualReview)))
  const link = viewer.getByLabel('HTTPS Desktop stream link')
  await link.fill(stream + '&token=secret')
  await click(viewer, 'Review connection')
  assert(await viewer.getByText(/separate DNS name/).isVisible())
  await link.fill(stream)
  await click(viewer, 'Review connection')
  assert(await viewer.getByText(desk, {exact:true}).isVisible())
  const old = await viewer.getByRole('button', {name:'Connect to desktop'}).elementHandle()
  await click(viewer, 'Change address')
  await link.fill(stream)
  await click(viewer, 'Review connection')
  await old.evaluate(element => element.click())
  assert.equal(await frame.count(), 0)
  assert.deepEqual(requests, [stream])
  await click(viewer, 'Connect to desktop')
  await viewer.frameLocator('iframe').getByRole('button', {name:'Desktop'}).waitFor()
  assert.deepEqual(requests, [stream, stream])
  assert.match(await frame.getAttribute('allow'), /publickey-credentials-get 'none'/)
  await click(viewer, 'Disconnect')
  assert.equal(await frame.count(), 0)

  // The tab and embedded viewer share one grant. A scripted click cannot
  // consume it and the external window gets neither an opener nor a referrer.
  assert(await viewer.evaluate(() => openPanel(false, '', manualReview)))
  await link.fill(stream)
  await click(viewer, 'Review connection')
  assert(await viewer.getByText('Host 3000000001 · App 42').isVisible())
  await viewer.evaluate(() => {
    window.opened = []
    window.realOpen = window.open
    window.open = (...args) => { opened.push(args); return null }
  })
  const tab = viewer.getByRole('button', {name:'Open desktop in a new tab'})
  await tab.evaluate(element => element.click())
  assert.deepEqual(await viewer.evaluate(() => opened), [])
  await tab.click()
  assert.deepEqual(await viewer.evaluate(() => opened), [[stream, '_blank', 'noopener,noreferrer']])
  assert.equal(await frame.count(), 0)
  assert.equal(await viewer.getByRole('button', {name:'Connect to desktop'}).count(), 0)
  await viewer.evaluate(() => { window.open = window.realOpen })
  await click(viewer, 'Return to Bluefin')

  if (engine === 'chromium') {
    await appPreview()
    await appPreview(true)
    await previewRecovery()

    for (const withSound of [false, true]) {
      const sender = await fixture()
      await pair(sender)
      assert(await viewer.evaluate(() => openPanel()))
      await viewer.evaluate(() => readyLink())
      if (withSound) await sender.getByRole('checkbox', {name:'Include audio if available'}).check()
      await click(sender, 'Choose a screen')
      assert.equal(await sender.evaluate(() => options.audio), withSound)
      await exchange(sender, viewer)
      await viewer.waitForFunction(() => document.querySelector('video')?.currentTime > .1)
      await viewer.getByText(/View only • Bluefin Connect/).waitFor()
      assert.notEqual(await pollAfterDeadline(viewer), null)
      assert.equal(await viewer.evaluate(() => document.querySelector('video').muted), true)
      if (withSound) {
        await click(viewer, 'Enable sound')
        assert.equal(await viewer.evaluate(() => document.querySelector('video').muted), false)
      }
      const pixel = await viewer.evaluate(() => {
        const ctx = document.createElement('canvas').getContext('2d')
        ctx.drawImage(document.querySelector('video'), 0, 0)
        return [...ctx.getImageData(20,20,1,1).data]
      })
      assert(pixel[1] > 185 && pixel[0] < 60)
      await sender.evaluate(() => surface.getVideoTracks()[0].dispatchEvent(new Event('ended')))
      assert.deepEqual(await sender.evaluate(() => [surface.active, stopped]), [false, 1])
      await viewer.evaluate(() => eventLink('ended'))
      assert.equal(await viewer.locator('video').count(), 0)
      assert.equal(await viewer.evaluate(() => stopped), withSound ? 2 : 1)
      await click(viewer, 'Return to Bluefin')
      await sender.close()
    }

    // The native codec has taken the frames, so encodeQueueSize is zero
    // even while the chip is busy. Model a one-frame latest-only source.
    const paced = await fixture()
    await pair(paced)
    await paced.evaluate(() => {
      const canvas = document.createElement('canvas')
      canvas.getContext('2d').fillRect(0, 0, 1, 1)
      let latest, reader, now = 1
      window.submitted = []
      window.configs = []
      window.MediaStreamTrackProcessor = class {
        constructor({maxBufferSize}) {
          if (maxBufferSize !== 1) throw Error('Unbounded capture')
          const deliver = () => {
            if (!reader || !latest) return
            reader({value:latest})
            reader = latest = undefined
          }
          window.pushFrame = timestamp => {
            latest?.close()
            latest = new VideoFrame(canvas, {timestamp, displayWidth:1920, displayHeight:1080})
            deliver()
          }
          this.readable = {getReader:() => ({
            read:() => new Promise(resolve => { reader = resolve; deliver() }),
            async cancel() { latest?.close(); reader?.({}) }
          })}
        }
      }
      window.VideoEncoder = class {
        static async isConfigSupported(config) { return {supported:config.hardwareAcceleration === 'prefer-hardware'} }
        encodeQueueSize = 0
        pending = []
        constructor(callbacks) { this.callbacks = callbacks; window.codec = this }
        configure(c) { configs.push([c.width, c.height, c.hardwareAcceleration ?? 'auto']) }
        encode(frame, {keyFrame}) {
          submitted.push([frame.timestamp, keyFrame])
          this.pending.push({type:keyFrame ? 'key' : 'delta', timestamp:frame.timestamp, byteLength:1, copyTo() {}})
        }
        flush() { return new Promise((resolve,reject) => { this.finish = resolve; this.reject = reject }) }
        drain(dropLast, elapsed = 100) {
          now += elapsed
          if (dropLast) this.pending.pop()
          for (const chunk of this.pending.splice(0)) this.callbacks.output(chunk)
          this.finish()
        }
        close() { this.state = 'closed'; this.reject?.(new Error('Closed')) }
      }
      Object.defineProperty(performance,'now',{value:() => now})
    })
    await click(paced, 'Choose a screen')
    const push = n => paced.evaluate(n => pushFrame(n), n)
    for (const n of [1,2,3,4]) await push(n)
    assert.deepEqual(await paced.evaluate(() => submitted), [[1,true],[2,false]])
    await paced.evaluate(() => codec.drain(true)) // Realtime encoder dropped the second input.
    await push(5)
    await paced.evaluate(() => codec.drain(false))
    await push(6)
    // No more changes. The final image must still be encoded on credit.
    assert.deepEqual(await paced.evaluate(() => submitted.map(([t]) => t)), [1,2,4,5])
    assert.deepEqual(await paced.evaluate(() => Array.from({length:4}, () => eventLink('poll','')[0])), [1,2,2,2])
    assert(await paced.evaluate(() => eventLink('media', Uint8Array.of(5,2))))
    assert.deepEqual(await paced.evaluate(() => submitted.at(-1)), [6,false])
    await paced.evaluate(() => { codec.close(); codec.callbacks.error() })
    await push(7)
    assert.deepEqual(await paced.evaluate(() => [configs,submitted.at(-1)]),
      [[[1920,1080,'prefer-hardware'],[1920,1080,'auto']], [7,true]])
    // Clear the remaining receipts, then model two saturated software
    // batches followed by sustained recovery with credit on every output.
    assert.deepEqual(await paced.evaluate(async () => {
      const ack = () => {
        if (!eventLink('media', Uint8Array.of(5,2))) throw Error('Lost credit')
      }
      ack()
      ack()
      for (let i = 0; i < 242; i++) {
        if (i) { pushFrame(7 + i * 2); await Promise.resolve() }
        pushFrame(8 + i * 2)
        await Promise.resolve()
        codec.drain(false, i < 2 ? 200 : 5)
        await Promise.resolve()
        for (let j = 0; j < 2; j++) {
          if (eventLink('poll','')[0] !== 2) throw Error('Lost video')
          ack()
        }
        await Promise.resolve()
      }
      pushFrame(491)
      await Promise.resolve()
      return [configs.slice(2), submitted.filter(([, key]) => key).map(([t]) => t)]
    }), [[], [1,7,127,247,367,487]])
    await paced.evaluate(() => window.dispatchEvent(new Event('bluefin-lock')))
    assert.deepEqual(await paced.evaluate(() => [surface.active, codec.state, stopped, eventLink('poll','')]),
      [false,'closed',1,null])
    await paced.close()

    // A successful handshake with only audio must not leave the viewer
    // connected indefinitely. Negotiate a real video track but send no frames.
    const audioOnly = await fixture()
    const noPicture = await fixture()
    await pair(audioOnly)
    assert(await noPicture.evaluate(() => openPanel()))
    await noPicture.evaluate(() => readyLink())
    await audioOnly.getByRole('checkbox', {name:'Include audio if available'}).check()
    await click(audioOnly, 'Choose a screen')
    await exchange(audioOnly, noPicture, false)
    assert(await noPicture.getByRole('button', { name:'Enable sound' }).isDisabled())
    assert.equal(await pollAfterDeadline(noPicture), null)
    assert.deepEqual(await noPicture.evaluate(() => [stopped, !!window.peer, !!document.querySelector('video')]), [1, false, false])
    await audioOnly.evaluate(() => eventLink('ended'))
    assert.equal(await audioOnly.evaluate(() => surface.active), false)
    await noPicture.close()
    await audioOnly.close()

    // Retirement must invalidate an outstanding picker or queued codec output.
    for (const mode of ['defer','deny','queued']) {
      const host = await fixture()
      await pair(host)
      await host.evaluate(mode => { window[mode] = true }, mode)
      await click(host, 'Choose a screen')
      if (mode === 'defer') {
        await host.keyboard.press('Escape')
        await host.evaluate(() => release())
        await host.waitForFunction(() => !surface.active)
      } else if (mode === 'queued') {
        await host.waitForFunction(() => wakes > 1)
        await host.evaluate(() => window.dispatchEvent(new Event('bluefin-lock')))
        assert.equal(await host.evaluate(() => surface.active), false)
      } else await host.getByText(/No screen shared/).waitFor()
      assert.deepEqual(await host.evaluate(() => [stopped, !!window.peer, eventLink('poll')]), [1, false, null])
      if (mode !== 'queued') assert.equal(await host.evaluate(() => wakes), 0)
      await host.close()
    }
    assert(await viewer.evaluate(() => openPanel()))
    await viewer.evaluate(() => readyLink())
    // Rust also rejects these before dispatch. The platform boundary must
    // reject short frames without constructing a player or a decoder.
    for (const bytes of [[1], [1, 0, 0], [2], [2, 1], [3, 1], [3, 2, 0]]) {
      assert.equal(await viewer.evaluate(b => eventLink('media', Uint8Array.from(b)), bytes), false)
      assert.equal(await viewer.locator('#bf-remote video').count(), 0)
    }
    await viewer.evaluate(() => {
      eventLink('signal', 'm=application 9 UDP/DTLS/SCTP webrtc-datachannel')
    })
    assert.equal(await viewer.evaluate(() => stopped), 3)
    const recovery = await viewer.locator("#bf-remote [role=status]").textContent()
    assert.match(recovery, /protected Bluefin Connect screen session/)
    assert.doesNotMatch(recovery, /\bcode\b|invitation/i)
  }
  if (engine === 'chromium') {
    async function host(surface = 'monitor', prepare = false) {
      const page = await fixture(true)
      await page.evaluate(surface => {
        const original = navigator.mediaDevices.getDisplayMedia
        Object.defineProperty(navigator.mediaDevices, 'getDisplayMedia', { value:async options => {
          const stream = await original(options)
          const track = stream.getVideoTracks()[0]
          track.getSettings = () => ({displaySurface:surface})
          return stream
        }})
        window.framesSent = []
        window.launched = window.disconnected = 0
        window.chrome ??= {}
        Object.defineProperty(window.chrome, 'runtime', {value:{
          sendMessage:async () => true,
          connect:() => {
            launched++
            return {
              onMessage:{addListener:fn => { window.approve = () => fn('approved') }},
              onDisconnect:{addListener:fn => { window.refuse = fn }},
              postMessage:frame => framesSent.push(frame),
              disconnect:() => { disconnected++ }
            }
          }
        }})
      },surface)
      if (prepare) {
        await page.evaluate(async () => {
          const {beginHost, hostAvailable} = await import('/remote.js')
          if (hostAvailable()) throw Error('Unverified bridge exposed hosting')
          await new Promise(resolve => setTimeout(resolve, 0))
          if (!hostAvailable() || launched) throw Error('Bridge discovery failed')
          window.closedHost = beginHost(() => false)
        })
        await click(page, 'Choose display and allow control')
        return page
      }
      await pair(page)
      await page.getByLabel('Allow keyboard and mouse').check()
      await click(page, 'Choose a screen')
      return page
    }
    const tab = await host('browser')
    await tab.getByText(/requires your entire single display/).waitFor()
    assert.deepEqual(await tab.evaluate(() => [launched, surface.active]),[0,false])
    await tab.close()
    const refusal = await host()
    await refusal.evaluate(() => refuse())
    assert.deepEqual(await refusal.evaluate(() => [launched, stopped, surface.active, framesSent]),[1,1,false,[]])
    await refusal.close()
    const late = await host()
    await late.evaluate(() => { window.dispatchEvent(new Event('bluefin-lock')); approve() })
    assert.deepEqual(await late.evaluate(() => [stopped, disconnected, surface.active, framesSent]),[1,1,false,[]])
    await late.close()

    const names = await fixture()
    assert.deepEqual(await names.evaluate(async () => {
      const {rememberDevice,deviceName} = await import('/remote.js')
      const saved = new Map()
      window.bluefinPreferences = {getItem:k=>saved.get(k),setItem:(k,v)=>saved.set(k,v)}
      const key = '1'.repeat(128)
      rememberDevice(key,3)
      rememberDevice(key,99)
      rememberDevice(key.slice(0,8),5)
      const labels = [deviceName(key), deviceName(key.slice(0,64)+'2'.repeat(64)),saved.size]
      window.bluefinRemote.active = false
      rememberDevice(key,4)
      labels.push(deviceName(key))
      window.bluefinRemote.active = true
      return [...labels,deviceName(key)]
    }), ['Mac','Linked device',1,'Linked device','Mac'])
    await names.close()

    for (const reason of ['long','lock','unapproved']) {
      const prepared = await host('monitor',true)
      if (reason !== 'unapproved') {
        await prepared.evaluate(() => approve())
        await prepared.locator('#bf-hosting').waitFor()
      }
      if (reason === 'long') {
        await prepared.evaluate(() => {
          const future = Date.now() + 2 * 86400000
          Date.now = () => future
          const later = performance.now() + 2 * 86400000
          Object.defineProperty(performance, 'now', {value:() => later})
        })
        await prepared.waitForFunction(() => framesSent.some(f => f[0] === 0))
        assert(await prepared.evaluate(() => surface.active))
        await click(prepared, 'Stop hosting')
      } else {
        await prepared.evaluate(reason => {
          window.dispatchEvent(new Event('bluefin-lock'))
          if (reason === 'unapproved') approve()
        }, reason)
      }
      await prepared.waitForFunction(() => !surface.active)
      assert.deepEqual(await prepared.evaluate(async () => {
        await closedHost
        return [disconnected, !!document.querySelector('#bf-hosting'),framesSent.some(f => f[0] > 1)]
      }), [1,false,false])
      await prepared.close()
    }

    for (const canvas of [false, true]) {
      const desktop = await host(), controller = await fixture()
      await controller.evaluate(canvas => {
        if (canvas) Object.defineProperty(window,'MediaStreamTrackGenerator',{value:undefined})
        openPanel()
        readyLink()
      }, canvas)
      await desktop.evaluate(() => approve())
      await exchange(desktop,controller)
      await click(controller,'Take control')
      const video = controller.locator(canvas ? '#bf-remote.wide canvas' : 'video')
      if (canvas) {
        const pixel = await video.evaluate(el => [...el.getContext('2d').getImageData(20,20,1,1).data])
        assert(pixel[1] > 185 && pixel[0] < 60)
        assert.equal(await controller.locator('video').count(), 0)
      }
      await video.evaluate(el => el.dispatchEvent(new KeyboardEvent('keydown',{code:'KeyD'})))
      const rect = await video.boundingBox()
      const x = rect.x + rect.width/2, y = rect.y + rect.height/2
      await controller.mouse.click(x,rect.y+1)
      await controller.mouse.click(x,y)
      await controller.mouse.wheel(0,100)
      await controller.keyboard.down('Shift')
      await controller.keyboard.press('a')
      await controller.keyboard.press('Escape')
      assert(await drain(controller,desktop))
      await desktop.waitForFunction(() => framesSent.some(f => f[0] === 1))
      const frames = await desktop.evaluate(() => framesSent.filter(f => f[0]))
      const move = frames.find(f=>f[0]===4)
      assert(Math.abs(move[1]*256+move[2]-32768)<512)
      assert(Math.abs(move[3]*256+move[4]-32768)<512)
      assert.deepEqual(frames.filter(f=>f[0]!==4),[[3,0,1],[3,0,0],[5,9],[2,225,1],[2,4,1],[2,4,0],[1]])
      await controller.keyboard.up('Shift')
      await click(controller,'Take control')
      await controller.keyboard.down('b')
      await video.evaluate(el => el.blur())
      assert(await drain(controller,desktop))
      await desktop.waitForFunction(() => framesSent.filter(f => f[0]===1).length === 2)
      await controller.keyboard.up('b')
      const tap = name => controller.getByRole('button', {name, exact:true}).tap()
      await tap('Take control')
      await controller.mouse.move(x-50, y)
      await controller.mouse.move(x, y, {steps:40})
      await tap('Keys')
      await controller.getByRole('button', {name:'D', exact:true}).evaluate(b => b.click())
      await tap('Shift')
      await tap('A')
      await tap('Enter')
      await tap('Right click')
      await tap('Scroll down')
      await tap('Release control')
      assert.equal(await controller.getByRole('button', {name:'Keys'}).count(), 0)
      assert(await drain(controller,desktop))
      const touched = await desktop.evaluate(() => {
        const sent = framesSent.filter(f => f[0])
        return sent.slice(sent.findLastIndex((f,i) => f[0] === 1 && i !== sent.length - 1) + 1)
      })
      // Heartbeats can divide the movement into multiple runs. Each run
      // must retain its final coordinates, with no loss of following edges.
      const path = touched.filter(f => f[0] === 4)
      assert(path.length > 0 && path.length < 41)
      assert(Math.abs(path.at(-1)[1]*256+path.at(-1)[2]-32768)<512)
      assert.deepEqual(touched.slice(path.length),[[2,225,1],[2,4,1],[2,4,0],[2,225,0],[2,40,1],[2,40,0],[3,2,1],[3,2,0],[5,11],[1]])
      await click(controller,'Take control')
      await controller.evaluate(() => { window.retired = true })
      await controller.keyboard.press('c')
      await controller.getByText(/Desktop control ended/).waitFor()
      assert(!await drain(controller,desktop))
      await desktop.waitForFunction(() => disconnected === 1)
      assert.deepEqual(await desktop.evaluate(() => [stopped,surface.active,framesSent.some(f=>f[0]===2 && f[1]===6)]),[1,false,false])
      await controller.close()
      await desktop.close()
    }
  }
  if (engine === 'chromium') {
  const expired = await fixture()
  assert(await expired.evaluate(() => openPanel()))
  await expired.evaluate(() => {
    const future = Date.now() + 121000
    Date.now = () => future
    readyLink()
  })
  assert.equal(await expired.evaluate(() => stopped), 1)
  await expired.getByText(/timed out/).waitFor()
  await expired.close()
  }
  assert.deepEqual(errors, [])
  assert.deepEqual(requests, [stream, stream])
  console.log(engine, 'remote desktop checks passed')
} finally {
  await browser.close()
}
