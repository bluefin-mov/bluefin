import { test } from 'node:test'
import assert from 'node:assert/strict'
import { controls } from '../site/playback.js'

function fixture() {
  let prompts = 0
  const handlers = {}
  const browser = {
    navigator: {mediaSession:{
      setActionHandler(name, handler) { handlers[name] = handler },
      setPositionState(state) { this.position = state }
    }},
    MediaMetadata: class { constructor(meta) {Object.assign(this,meta)} }
  }
  const element = () => Object.assign(new EventTarget(), {
    isConnected:true, paused:false, currentTime:2, duration:90, playbackRate:1,
    pause(){this.paused=true}, async play(){this.paused=false},
    remote:{async prompt(){prompts++}}
  })
  return { element, handlers, session:browser.navigator.mediaSession, api:controls(browser, async () => ({ audioCodec: 'flac' })), prompts:()=>prompts }
}

test('system controls own only the current player and stop on dismissal', () => {
  const {api, handlers, element, session} = fixture()
  const a = element(), b = element()
  api.attach(a, 'First', 'A', true)
  handlers.pause()
  assert(a.paused)
  handlers.seekforward({seekOffset: 100})
  assert.equal(a.currentTime,90)
  api.attach(b, 'Second', 'B', true)
  api.clear(a)
  a.dispatchEvent(new Event('pause'))
  assert.equal(session.playbackState,'playing')
  assert.equal(session.metadata.title,'Second')
  handlers.seekbackward({})
  assert.equal(b.currentTime,0)
  api.clear(b)
  assert.equal(handlers.pause,null)
  assert.equal(session.metadata,null)
  assert.equal(session.position,undefined)
})

test('no automatic routing, no private source handoff and no stale route actions', () => {
  const {api, prompts, element} = fixture()
  const a = element()
  api.attach(a, 'Private', '', false)
  api.route()
  assert.equal(prompts(),0)
  api.attach(a, 'Public', '', true)
  assert.equal(prompts(),0)
  api.route()
  assert.equal(prompts(),1)
  a.disableRemotePlayback = true
  api.route()
  api.clear(a)
  api.route()
  assert.equal(prompts(),1)
})

test('an explicit share contains only the current display title and omits routes', async () => {
  const sent = []
  const api = controls({navigator:{async share(body) { sent.push(body) }}})
  const video = Object.assign(new EventTarget(), {isConnected:true, currentSrc:'blob:local/video'})
  api.attach(video,'Song','Artist',false)
  assert.deepEqual(sent,[])
  await api.share()
  for (const title of ['https://example.invalid/title', '/home/user/song', 'D:\\source', 'a\nb']) {
    api.attach(video,title,'',true)
    assert.equal(api.canShare(), false)
    await api.share()
  }
  api.attach(video,'New song','',true)
  await api.share()
  api.clear(video)
  await api.share()
  assert.deepEqual(sent, [{text:'Song'}, {text:'New song'}])
})

test('only the currently selected local blob can set quality', async () => {
  const { api, element } = fixture()
  const a = element(), b = element()
  const local = 'blob:https://example.invalid/local'
  const file = new Blob(['fLaC', new Uint8Array(96)], {type:'audio/aac'})
  api.fileOpened(local,file)
  a.currentSrc = local
  api.attach(a,'One','',false)
  a.dispatchEvent(new Event('loadedmetadata'))
  api.attach(b,'Two','',false)
  await new Promise(resolve=>setImmediate(resolve))
  assert.equal(a.__bluefinQuality,undefined)
  assert.equal(b.__bluefinQuality,undefined)
  b.currentSrc = local
  b.dispatchEvent(new Event('loadedmetadata'))
  await new Promise(resolve=>setImmediate(resolve))
  assert.deepEqual(b.__bluefinQuality,{audioCodec:'flac',byteCount:file.size})
  api.fileClosed(local)
  api.clear(b)
  api.attach(a,'Three','',false)
  a.dispatchEvent(new Event('loadedmetadata'))
  assert.equal(a.__bluefinQuality,undefined)
  api.clear(a)
})

test('AirPlay opens once on the active public element and never on a previous player', () => {
  const {api, prompts, element} = fixture()
  const receiver = element()
  const movie = element()
  const calls = []
  for (const player of [receiver, movie]) {
    player.webkitShowPlaybackTargetPicker = function () { calls.push(this) }
  }
  api.attach(receiver, 'Station', '', true)
  assert.equal(calls.length, 0)
  api.route()
  api.attach(movie, 'Film', '', true)
  api.clear(receiver)
  api.route()
  api.clear(movie)
  api.route()
  assert.deepEqual(calls, [receiver, movie])
  assert.equal(prompts(), 0)
})

function feedback(t) {
  t.mock.timers.enable({apis:['setTimeout']})
  const message = {textContent:''}
  const close = new EventTarget()
  const details = {}, stats = {}, progress = {removeAttribute(key){ delete this[key] }}
  const parts = {button:close,'[role=status]':message,'#buffer-details':details,'#buffer-stats':stats,progress}
  const notice = {hidden:true, querySelector:key => parts[key]}
  const browser = {navigator:{}, document:{getElementById:key => key === 'playback-notice' && notice}}
  const api = controls(browser)
  const attach = () => {
    const v = Object.assign(new EventTarget(), {
      paused:false, currentTime:0, readyState:0, isConnected:true,
      hasAttribute(name) {return !!this[name]},
      emit(type) {this.dispatchEvent(new Event(type))}
    })
    api.attach(v,'Title','',false)
    return v
  }
  return {api, attach, message, notice, close, details, stats, progress, tick:ms=>t.mock.timers.tick(ms)}
}

test('switching apps keeps loading video and room output inline while preserving intentional PiP', () => {
  const browser = Object.assign(new EventTarget(), {navigator:{},document:new EventTarget()})
  const decoder = () => Object.assign(new EventTarget(), {
    autoPictureInPicture:true, disablePictureInPicture:false,
    hasAttribute(name) { return name === 'data-bluefin-pip' && !!this.ticket },
    setAttribute() {}, webkitSetPresentationMode(mode) { this.webkitPresentationMode = mode }
  })
  const media = decoder(), canvas = decoder()
  browser.document.getElementById = id => id === 'bf-room-output' ? canvas : null
  const api = controls(browser)
  api.attach(media, 'Movie', '', false)
  for (const event of ['visibilitychange','pagehide','pageshow']) {
    for (const video of [media, canvas]) video.webkitPresentationMode = 'picture-in-picture'
    const target = event === 'visibilitychange' ? browser.document : browser
    target.dispatchEvent(new Event(event))
    for (const video of [media, canvas]) {
      assert.equal(video.webkitPresentationMode, 'inline')
      assert(video.disablePictureInPicture && !video.autoPictureInPicture)
    }
  }
  media.ticket = 'active'
  media.webkitPresentationMode = canvas.webkitPresentationMode = 'picture-in-picture'
  browser.document.dispatchEvent(new Event('visibilitychange'))
  assert.equal(media.webkitPresentationMode, 'picture-in-picture')
  assert.equal(canvas.webkitPresentationMode, 'inline')
  api.clear(media)
})

test('a library failure replaces loading, dismissal retires feedback, and retry gets a clean transport', t => {
  const {api,attach,message,notice,stats,close,tick} = feedback(t)
  const v = attach()
  v.id = 'media'
  tick(900)
  assert(!notice.hidden)
  const retired = v.__bluefinTransfer
  retired.feedback('failed')
  v.emit('emptied')
  tick(2000)
  assert.match(message.textContent,/failed/i)
  assert.equal(stats.textContent,'')
  assert.equal(api.dock(true),true)
  v.emit('waiting')
  tick(30000)
  assert(notice.hidden)
  api.clear(v)
  const next = attach()
  next.emit('playing')
  retired.feedback('failed')
  tick(30000)
  assert(notice.hidden)
  next.__bluefinTransfer.feedback('blocked')
  assert(!close.hidden && /Press Play/.test(message.textContent))
  next.emit('playing')
  assert(notice.hidden)
  api.clear(next)
})

test('minimizing during loading suppresses late events without pausing playback', t => {
  const {api,attach,notice,tick} = feedback(t)
  const v = attach()
  assert.equal(api.dock(true),false)
  v.emit('loadstart')
  v.emit('waiting')
  tick(5000)
  assert(notice.hidden && !v.paused)
  api.dock(false)
  tick(900)
  assert(!notice.hidden)
  api.clear(v)
  v.emit('waiting')
  tick(5000)
  assert(notice.hidden)
})

test('a decoder retry and an arbitrarily slow stream never become a terminal error', t => {
  const {attach,message,notice,tick} = feedback(t)
  const v = attach()
  v.error = {code:4}
  v.emit('error')
  // The native fallback clears the error in the same event dispatch.
  v.error = null
  v.emit('emptied')
  v.emit('loadstart')
  tick(100)
  assert(notice.hidden)
  tick(120000)
  assert.equal(message.textContent,'Loading…')
  v.readyState = 3
  v.emit('canplay')
  assert(notice.hidden)
  v.currentTime = 12
  v.readyState = 1
  v.emit('waiting')
  tick(1000)
  assert.equal(message.textContent,'Buffering…')
  v.emit('playing')
  assert(notice.hidden)
  v.emit('stalled')
  v.emit('pause')
  tick(5000)
  assert(notice.hidden)
})

test('HLS recovery, terminal errors, dismissal and ownership are independent of Media Session', t => {
  const {api,attach,notice,close,tick} = feedback(t)
  const v = attach()
  v['data-hls-managed'] = true
  v.error = {code:3}
  v.emit('error')
  tick(1)
  assert(notice.hidden)
  v['data-stream-failed'] = true
  v.emit('error')
  tick(5)
  assert(!notice.hidden && !close.hidden)
  close.dispatchEvent(new Event('click'))
  assert(notice.hidden)
  v.emit('error')
  tick(5)
  assert(!notice.hidden)
  v.emit('playing')
  assert(notice.hidden)
  v.emit('error')
  const next = attach()
  next.emit('playing')
  v.emit('error')
  tick(1000)
  assert(notice.hidden)
  next.error = {code:1}
  next.emit('error')
  tick(1000)
  assert(notice.hidden)
  next.error = {code:2}
  next.emit('error')
  api.clear(next)
  tick(1000)
  assert(notice.hidden)
})

test('slow media counts only playable seconds and the current transfer, and stops sampling on detach', t => {
  const {api,attach,notice,tick,progress,stats,details} = feedback(t)
  const clip = attach()
  clip.currentTime = 10
  clip.buffered = {length:2,start:i=>[0,50][i],end:i=>[11.5,65][i]}
  Object.assign(clip.__bluefinTransfer,{measured:true,bytes:3000})
  tick(799)
  assert(notice.hidden)
  tick(1)
  assert.equal(progress.max,3)
  assert.equal(progress.value,1.5)
  assert.match(stats.textContent,/1.5 of 3 s buffered.*elapsed.*B\/s/)
  clip.currentTime = 25
  tick(1000)
  assert.equal(progress.value,undefined)
  assert.match(stats.textContent,/0 B\/s/)
  api.clear(clip)
  tick(3000)
  assert(notice.hidden && details.hidden)
  assert.equal(clip.__bluefinTransfer,undefined)
  assert.equal(stats.textContent,'')
})
