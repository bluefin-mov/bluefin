// Two isolated browsers, real peer connections, generated pixels and local
// signaling. No live relay, real desktop, provider accounts or gateway needed.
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
  const page = await browser.newPage({ reducedMotion: 'reduce', viewport: {width:390, height:760} })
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
    window.openPanel = (hosted = false, url = '', review = null, mode = url || review ? 'gateway' : 'view') => {
      meta.content = url
      return openRemote(mode === 'gateway' ? null : event => {
        window.eventLink = event
        window.wakes = 0
        window.readyLink = () => event('ready', '', () => { window.wakes++ }, () => !window.retired)
        calls.push(mode)
        return () => { window.stopped++ }
      }, hosted, review, mode, 'Bluefin a1b2c3d4')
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
        window.audio = new AudioContext()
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
async function exchange(from, to) {
  await from.waitForFunction(() => wakes > 0)
  const packet = await from.evaluate(() => eventLink('poll'))
  assert(packet)
  assert.deepEqual(await from.evaluate(() => {
    peer.dispatchEvent(new Event('icegatheringstatechange'))
    return [wakes, eventLink('poll')]
  }), [1, ''])
  await to.evaluate(sdp => eventLink('signal', sdp), packet)
}
try {
  const denied = await fixture()
  assert.deepEqual(await denied.evaluate(() => {
    bluefinRemote.active = false
    return [openPanel(), openPanel(false, '', null, 'share'), calls]
  }), [false, false, []])
  assert(await denied.evaluate(() => {
    bluefinRemote.active = true
    return openPanel(false, '', null, 'share')
  }))
  await denied.evaluate(() => eventLink('denied', ''))
  assert(await denied.getByText(/same personal passkey/).isVisible())
  assert.deepEqual(await denied.evaluate(() => [picks, stopped, !!window.peer]), [0, 1, false])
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
    for (const withSound of [false, true]) {
      const sender = await fixture()
      await pair(sender)
      assert(await viewer.evaluate(() => openPanel()))
      await viewer.evaluate(withSound => {
        // Also exercise the fallback on browsers without frame callbacks.
        if (withSound) delete HTMLVideoElement.prototype.requestVideoFrameCallback
        readyLink()
      }, withSound)
      if (withSound) await sender.getByRole('checkbox').check()
      await click(sender, 'Choose a screen')
      assert.equal(await sender.evaluate(() => options.audio), withSound)
      await exchange(sender, viewer)
      await exchange(viewer, sender)
      await viewer.waitForFunction(() => document.querySelector('video')?.currentTime > .1)
      await viewer.getByText(/View only • Direct connection/).waitFor()
      assert.equal(await pollAfterDeadline(viewer), '')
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

    // A successful handshake with only audio must not leave the viewer
    // connected indefinitely. Negotiate a real video track but send no frames.
    const audioOnly = await fixture()
    const noPicture = await fixture()
    await pair(audioOnly)
    assert(await noPicture.evaluate(() => openPanel()))
    await noPicture.evaluate(() => readyLink())
    await audioOnly.getByRole('checkbox').check()
    await click(audioOnly, 'Choose a screen')
    await audioOnly.evaluate(() => peer.getSenders().find(s => s.track.kind === 'video').replaceTrack(null))
    await exchange(audioOnly, noPicture)
    await exchange(noPicture, audioOnly)
    await noPicture.waitForFunction(() => peer.connectionState === 'connected')
    assert(await noPicture.getByRole('button', { name:'Enable sound' }).isDisabled())
    assert.equal(await pollAfterDeadline(noPicture), null)
    assert.deepEqual(await noPicture.evaluate(() => [stopped, peer.connectionState, !!document.querySelector('video')]), [1, 'closed', false])
    await audioOnly.evaluate(() => eventLink('ended'))
    assert.equal(await audioOnly.evaluate(() => surface.active), false)
    await noPicture.close()
    await audioOnly.close()

    // The picker may still be open or ICE gathering may finish after cancel.
    for (const mode of ['defer','deny','gathering']) {
      const host = await fixture()
      await pair(host)
      await host.evaluate(mode => {
        if (mode === 'gathering') {
          Object.defineProperty(RTCPeerConnection.prototype, 'iceGatheringState', {
            get: () => window.complete ? 'complete' : 'gathering',
          })
        } else window[mode] = true
      }, mode)
      await click(host, 'Choose a screen')
      if (mode === 'defer') {
        await host.keyboard.press('Escape')
        await host.evaluate(() => release())
        await host.waitForFunction(() => !surface.active)
      } else if (mode === 'gathering') {
        await host.waitForFunction(() => peer.localDescription)
        await host.evaluate(() => {
          window.dispatchEvent(new Event('bluefin-lock'))
          window.complete = true
          peer.dispatchEvent(new Event('icegatheringstatechange'))
        })
        assert.equal(await host.evaluate(() => surface.active), false)
      } else await host.getByText(/No screen shared/).waitFor()
      assert.deepEqual(await host.evaluate(() => [stopped, wakes, eventLink('poll')]), [1, 0, null])
      await host.close()
    }
    assert(await viewer.evaluate(() => openPanel()))
    await viewer.evaluate(() => {
      readyLink()
      eventLink('signal', 'm=application 9 UDP/DTLS/SCTP webrtc-datachannel')
    })
    assert.equal(await viewer.evaluate(() => stopped), 3)
    const recovery = await viewer.locator("#bf-remote [role=status]").textContent()
    assert.match(recovery, /select the linked device again in Remote/)
    assert.doesNotMatch(recovery, /code|invitation/i)
  }
  if (engine === 'chromium') {
    async function host(surface = 'monitor') {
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

    const desktop = await host(), controller = await fixture()
    await controller.evaluate(() => { openPanel(); readyLink() })
    await desktop.evaluate(() => approve())
    await exchange(desktop,controller)
    await exchange(controller,desktop)
    await click(controller,'Take control')
    const video = controller.locator('video')
    await video.evaluate(el => el.dispatchEvent(new KeyboardEvent('keydown',{code:'KeyD'})))
    const rect = await video.boundingBox()
    const x = rect.x + rect.width/2, y = rect.y + rect.height/2
    await controller.mouse.click(x,rect.y+1)
    await controller.mouse.click(x,y)
    await controller.mouse.wheel(0,100)
    await controller.keyboard.down('Shift')
    await controller.keyboard.press('a')
    await controller.keyboard.press('Escape')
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
    await desktop.waitForFunction(() => framesSent.filter(f => f[0]===1).length === 2)
    await controller.keyboard.up('b')
    await click(controller,'Take control')
    await controller.evaluate(() => { window.retired = true })
    await controller.keyboard.press('c')
    await controller.getByText(/Desktop control ended/).waitFor()
    await desktop.waitForFunction(() => disconnected === 1)
    assert.deepEqual(await desktop.evaluate(() => [stopped,surface.active,framesSent.some(f=>f[0]===2 && f[1]===6)]),[1,false,false])
    await controller.close()
    await desktop.close()
  }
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
  assert.deepEqual(errors, [])
  assert.deepEqual(requests, [stream, stream])
  console.log(engine, 'remote desktop checks passed')
} finally {
  await browser.close()
}
