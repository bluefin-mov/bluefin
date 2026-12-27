// Two isolated browsers, real peer connections, generated pixels and local
// signaling. No live relay, real desktop, provider accounts or gateway needed.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const engine = process.argv[2] || 'chromium'
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
const module = readFileSync(process.argv[3] ? resolve(process.argv[3]) : new URL('../remote.js', import.meta.url))
const origin = 'https://bluefin.home.example.org'
const desk = 'https://desk.home.example.org'
const stream = desk + '/stream.html?hostId=3000000001&appId=42'
const invite = 'bfs1-' + 'Z'.repeat(128)
const errors = [], requests = []

async function fixture() {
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
  await page.evaluate(async code => {
    const { openRemote } = await import('/remote.js')
    const meta = document.createElement('meta')
    meta.name = 'bluefin-moonlight'
    document.head.append(meta)
    window.calls = []
    window.stopped = 0
    window.openPanel = (hosted = false, url = '') => {
      meta.content = url
      return openRemote((input, event) => {
        window.eventLink = event
        calls.push(input)
        if (!input) event('invite', code)
        return () => { window.stopped++ }
      }, hosted)
    }
    window.picks = 0
    Object.defineProperty(navigator.mediaDevices, 'getDisplayMedia', { value: async options => {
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
  }, invite)
  return page
}
function click(page, name) {
  return page.getByRole('button', { name, exact:true }).click()
}
async function pair(page) {
  assert(await page.evaluate(() => openPanel()))
  await click(page, 'Share this screen')
  const input = page.getByLabel('Paste viewer code')
  for (const kind of ['bfg1-', 'bfw1-', 'bfs1-invalid']) {
    await input.fill(kind + invite.slice(5))
    await click(page, 'Pair with viewer')
  }
  assert.deepEqual(await page.evaluate(() => calls), [])
  await input.fill(invite)
  await click(page, 'Pair with viewer')
  assert.deepEqual(await page.evaluate(() => calls), [invite])
  await page.evaluate(() => eventLink('ready'))
  assert.equal(await page.evaluate(() => picks), 0)
}
async function exchange(from, to) {
  const packet = await from.waitForFunction(() => eventLink('poll'))
  await to.evaluate(sdp => eventLink('signal', sdp), await packet.jsonValue())
}
try {
  const viewer = await fixture()
  for (const [hosted, url] of [
    [false, stream], [true, stream + '&token=test'], [true, stream + '#x'],
    [true, stream.replace(desk, origin)], [true, stream.replace('https:', 'http:')],
    [true, stream.replace('desk.', 'login@desk.')], [true, stream.replace('example.org', 'other.org')],
    [true, stream.replace('42', '4294967296')], [true, stream.replace('stream.html', 'login.html')],
  ]) {
    assert(await viewer.evaluate(([hosted, url]) => openPanel(hosted, url), [hosted,url]))
    assert.equal(await viewer.getByText(/Moonlight/).count(), 0)
    await click(viewer, 'Close')
  }
  assert(await viewer.evaluate(url => openPanel(true, url), stream))
  assert.equal(await viewer.evaluate(() => openPanel()), false)
  await click(viewer, 'Open my computer with Moonlight')
  assert.deepEqual(requests, [])
  await click(viewer, 'Connect to desktop')
  await viewer.frameLocator('iframe').getByRole('button', {name:'Desktop'}).waitFor()
  const frame = viewer.locator('iframe')
  assert.equal(await frame.getAttribute('sandbox'), 'allow-scripts allow-same-origin allow-pointer-lock')
  assert.match(await frame.getAttribute('allow'), /display-capture 'none'/)
  assert.deepEqual(requests, [stream])
  await viewer.evaluate(() => window.dispatchEvent(new Event('bluefin-retire-media')))
  assert.equal(await frame.count(), 0)

  if (engine === 'chromium') {
    for (const withSound of [false, true]) {
      const sender = await fixture()
      await pair(sender)
      assert(await viewer.evaluate(() => openPanel()))
      await click(viewer, 'View a screen')
      assert.equal(await viewer.getByLabel('Viewer code').inputValue(), invite)
      await viewer.evaluate(() => eventLink('ready'))
      if (withSound) await sender.getByRole('checkbox').check()
      await click(sender, 'Choose a screen')
      assert.equal(await sender.evaluate(() => options.audio), withSound)
      await exchange(sender, viewer)
      await exchange(viewer, sender)
      await viewer.waitForFunction(() => document.querySelector('video')?.currentTime > .1)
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

    for (const mode of ['defer','deny']) {
      const host = await fixture()
      await pair(host)
      await host.evaluate(mode => { window[mode] = true }, mode)
      await click(host, 'Choose a screen')
      if (mode === 'defer') {
        await host.keyboard.press('Escape')
        await host.evaluate(() => release())
        await host.waitForFunction(() => !surface.active)
      } else await host.getByText(/No screen shared/).waitFor()
      assert.equal(await host.evaluate(() => stopped), 1)
      await host.close()
    }
    assert(await viewer.evaluate(() => openPanel()))
    await click(viewer, 'View a screen')
    await viewer.evaluate(() => {
      eventLink('ready')
      eventLink('signal', 'm=application 9 UDP/DTLS/SCTP webrtc-datachannel')
    })
    assert.equal(await viewer.evaluate(() => stopped), 3)
  }
  const expired = await fixture()
  assert(await expired.evaluate(() => openPanel()))
  await click(expired, 'View a screen')
  await expired.evaluate(() => {
    const future = Date.now() + 121000
    Date.now = () => future
    eventLink('ready')
  })
  assert.equal(await expired.evaluate(() => stopped), 1)
  await expired.getByText(/timed out/).waitFor()
  await expired.close()
  assert.deepEqual(errors, [])
  assert.deepEqual(requests, [stream])
  console.log(engine, 'remote desktop checks passed')
} finally {
  await browser.close()
}
