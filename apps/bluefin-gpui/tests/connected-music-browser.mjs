// The connected NAS browser route, using the real media worker and mesh
// browser bridge with disposable PCM bytes in place of a connected account.
// node tests/connected-music-browser.mjs [chromium|webkit] [--local-conversion]
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {createServer} from 'node:http'
import {readFileSync} from 'node:fs'

const engine = process.argv[2] || 'chromium'
const localConversion = process.argv.includes('--local-conversion')
const scripts = new Map([
  ['/media-worker.js', '../../bluefin-universal/media-worker.js'],
  ['/mesh-platform.js', '../../bluefin-universal/mesh-platform.js'],
  ['/web-player.js', '../../bluefin-universal/web-player.js'],
  ['/playback.js', '../site/playback.js'],
  ['/shared-file.js', '../site/shared-file.js'],
  ['/mediabunny.min.js', '../../bluefin-universal/vendor/mediabunny.min.mjs'],
  ['/music-session.js', '../music-session.js']
].map(([route, path]) => [route, readFileSync(new URL(path, import.meta.url))]))
const unexpected = [], errors = []
const server = createServer((req, res) => {
  if (scripts.has(req.url)) {
    res.writeHead(200, {'Content-Type':'text/javascript'})
    return res.end(scripts.get(req.url))
  }
  if (req.url === '/' || req.url === '/favicon.ico') {
    res.writeHead(200, {'Content-Type':'text/html'})
    return res.end('<!doctype html><button>Play fixture</button><video id="media" hidden playsinline data-bluefin-song></video><span id="media-status"></span><aside id="playback-notice" hidden><p role="status"></p><button>Dismiss</button><div id="buffer-details"><progress></progress><p id="buffer-stats"></p></div></aside>')
  }
  unexpected.push(req.url)
  res.writeHead(404)
  res.end()
})
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
let browser
try {
  browser = await createRequire(import.meta.url)('playwright')[engine].launch()
  const context = await browser.newContext()
  const page = await context.newPage()
  page.setDefaultTimeout(10000)
  page.on('pageerror', e => errors.push(e.message))
  const origin = 'http://127.0.0.1:' + server.address().port
  await context.route('**/*', route => new URL(route.request().url()).origin === origin
    ? route.continue() : (unexpected.push('outside request'), route.abort()))
  await page.goto(origin)
  await page.evaluate(async () => {
    await navigator.serviceWorker.register('/media-worker.js')
    await navigator.serviceWorker.ready
  })
  await page.waitForFunction(() => !!navigator.serviceWorker.controller)
  await page.evaluate(async localConversion => {
    const {setMeshMediaHandler} = await import('/mesh-platform.js')
    const {controls} = await import('/playback.js')
    window.binding = await import('/web-player.js')
    window.music = await import('/music-session.js')
    if (localConversion) window.bluefinLocalPlayback = (await import('/shared-file.js')).playSharedFile
    window.transport = controls(window)
    window.bluefinPlaying = transport.attach
    window.requests = []
    window.freed = 0
    window.handlers = {}
    if (navigator.mediaSession) {
      const register = navigator.mediaSession.setActionHandler.bind(navigator.mediaSession)
      navigator.mediaSession.setActionHandler = (name, action) => {
        handlers[name] = action
        return register(name, action)
      }
    }
    // Twelve seconds of silence is a decoding fixture, with no recording,
    // title, filesystem path, provider credential or external request.
    const sampleRate = 16000, size = sampleRate * 12 * 4
    const wav = new Uint8Array(44 + size), view = new DataView(wav.buffer)
    const text = (offset, value) => wav.set(new TextEncoder().encode(value), offset)
    text(0,'RIFF'); view.setUint32(4,wav.length - 8,true); text(8,'WAVEfmt ')
    view.setUint32(16,16,true); view.setUint16(20,1,true); view.setUint16(22,2,true)
    view.setUint32(24,sampleRate,true); view.setUint32(28,sampleRate * 4,true)
    view.setUint16(32,4,true); view.setUint16(34,16,true)
    text(36,'data'); view.setUint32(40,size,true)
    const handle = 'bluefin-mesh-v1:' + 'a'.repeat(64)
    const upstream = 'https://library.example.test/Audio/fixture/stream'
    setMeshMediaHandler(async (key, method, url, range) => {
      if (key !== handle || url !== upstream || !['GET','HEAD'].includes(method)) throw Error('Unexpected mesh request')
      requests.push({method, range})
      const match = range && /^bytes=(\d+)-(\d*)$/.exec(range)
      if (range && !match) throw Error('Unexpected range')
      let cursor = match ? Number(match[1]) : 0
      const end = match?.[2] ? Math.min(wav.length - 1,Number(match[2])) : wav.length - 1
      return {
        head:() => JSON.stringify({status:range ? 206 : 200, headers:[
          ['Content-Type','audio/wav'], ['Content-Length',String(end - cursor + 1)],
          ['Accept-Ranges','bytes'], ...(range ? [['Content-Range',`bytes ${cursor}-${end}/${wav.length}`]] : [])]}),
        next:async () => {
          if (cursor > end) return null
          const next = Math.min(end + 1,cursor + 8192)
          const bytes = wav.slice(cursor,next)
          cursor = next
          return bytes
        },
        cancel() {}, free() { freed++ }
      }
    })
    window.video = document.querySelector('#media')
    window.start = async (position = 0) => binding.startMedia('https://library.example.test/','',JSON.stringify({
      prefix:'/Audio/fixture/', url:upstream, hls:false, live:false, offset:0,
      method:localConversion ? 'LocalPlayback' : 'DirectPlay', tracks:[{kind:'Audio',index:0}],
      selection:{position,audio:0}, item:{Type:'Audio',RunTimeTicks:120000000}
    }),false,handle)
    window.bindSong = title => {
      const session = music.openMusic(video,true,0,true,(command,value) => {
        if (command === 'play' || command === 'pause') binding.controlMedia(owner,'pause',command === 'pause')
        if (command === 'seek') binding.controlMedia(owner,'seek',value)
      })
      if (!session) throw Error('Admitted library song did not bind')
      session.publish(title,'Fixture artist','Fixture album')
      return session
    }
    transport.attach(video,'Unverified','',false)
    window.beforeAdmission = music.openMusic(video,true,0,true,() => {})
    document.querySelector('button').onclick = () => { window.started = start().then(value => {window.owner = value}) }
  }, localConversion)
  assert.equal(await page.evaluate(() => beforeAdmission), undefined)
  await page.getByRole('button', {name:'Play fixture'}).click()
  await page.evaluate(() => started)
  await page.waitForFunction(() => video.currentTime > .1 && video.readyState >= 2)
  const first = await page.evaluate(() => {
    window.song = bindSong('First fixture')
    window.savedPause = handlers.pause
    window.decoder = video
    return {src:video.currentSrc,time:video.currentTime,hidden:video.hidden,loaded:JSON.parse(binding.sampleMedia(owner)).loaded}
  })
  assert(first.loaded && first.hidden)
  assert.match(first.src,localConversion ? /^blob:/ : /\/bluefin-media\/[a-f0-9]{32}\/0$/)
  assert.equal(await page.evaluate(() => transport.dock(true)), false)
  await page.waitForFunction(before => video.currentTime > before + .2, first.time)
  assert.equal(await page.evaluate(() => document.body.hasAttribute('data-player-docked')), true)
  await page.evaluate(() => handlers.pause())
  await page.waitForFunction(() => video.paused)
  await page.evaluate(() => handlers.seekto({seekTime:4}))
  await page.waitForFunction(() => Math.abs(video.currentTime - 4) < .1)
  await page.evaluate(() => handlers.play())
  await page.waitForFunction(() => video.currentTime > 4.1 && !video.paused)
  assert.equal(await page.evaluate(src => {transport.dock(false); return video === decoder && video.currentSrc === src},first.src), true)
  // A track switch reuses #media but must retire the previous song's actions.
  await page.evaluate(async () => { window.previous = owner; window.owner = await start(2); song.close(); song = bindSong('Second fixture'); savedPause() })
  await page.waitForFunction(() => video.currentTime > 2.1 && !video.paused)
  assert.equal(await page.evaluate(() => navigator.mediaSession.metadata.title), 'Second fixture')
  assert.equal(await page.evaluate(() => JSON.parse(binding.sampleMedia(previous)).loaded), false)
  await page.evaluate(async () => { await binding.stopMedia(owner); transport.clear(video) })
  assert.equal(await page.evaluate(() => video.paused && !video.getAttribute('src') && !video.__bluefinOutputOwner), true)
  assert.equal(await page.evaluate(() => navigator.mediaSession.metadata), null)
  assert.equal(await page.evaluate(() => handlers.pause), null)
  assert.equal(await page.evaluate(() => localStorage.length + sessionStorage.length), 0)
  assert(await page.evaluate(() => requests.length > 0 && freed > 0))
  assert.deepEqual(unexpected, [])
  assert.deepEqual(errors, [])
  console.log('PASS ' + engine + ' ' + (localConversion ? 'local conversion' : 'direct play') + ': connected NAS mesh audio, real service-worker route/decoder, dock/expand continuity, pause/seek, track replacement, retired controls, no outside requests or storage')
} finally {
  await browser?.close()
  await new Promise(resolve => server.close(resolve))
}
