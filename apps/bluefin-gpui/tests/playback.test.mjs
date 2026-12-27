import { test } from 'node:test'
import assert from 'node:assert/strict'
import { resolveObjectURL } from 'node:buffer'
import { controls } from '../site/playback.js'
import { openMusic } from '../music-session.js'

function fixture() {
  let prompts = 0
  const handlers = {}
  const browser = Object.assign(new EventTarget(), {
    URL,
    navigator: {mediaSession:{
      setActionHandler(name, handler) { handlers[name] = handler },
      setPositionState(state) { this.position = state }
    }},
    MediaMetadata: class { constructor(meta) {Object.assign(this,meta)} }
  })
  const element = () => Object.assign(new EventTarget(), {
    isConnected:true, paused:false, currentTime:2, duration:90, playbackRate:1,
    hasAttribute(key) { return key === 'data-bluefin-song' && !!this.song },
    pause(){this.paused=true}, async play(){this.paused=false},
    remote:{async prompt(){prompts++}}
  })
  return { browser, element, handlers, session:browser.navigator.mediaSession, api:controls(browser, async () => ({ audioCodec: 'flac' })), prompts:()=>prompts }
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

function songFixture() {
  const f = fixture()
  const media = Object.assign(f.element(), {song:true, currentSrc:'blob:private-media'})
  const calls = []
  const open = (library = false, offset = 0, multiple = true) =>
    openMusic(media, library, offset, multiple, (...args) => calls.push(args), f.browser)
  return {...f, media, calls, open, emit:type => media.dispatchEvent(new Event(type))}
}

test('static music waits for admission and shares only a verified track title', async () => {
  const {browser, api, media, open, handlers, session} = songFixture()
  browser.bluefinPlaying = api.attach
  const shares = []
  browser.navigator.share = async data => shares.push(data)
  api.attach(media,'unverified local name','Private library',false)
  assert.equal(open(true), undefined)
  assert.equal(session.metadata, undefined)
  assert.equal(handlers.play, undefined)
  assert(!api.canShare())
  media.__bluefinOutputOwner = {}
  const owner = open(true)
  owner.publish('Song', 'Artist', 'Album', new Uint8Array([1,2,3]))
  const {artwork, ...tags} = session.metadata
  assert.deepEqual(tags, {title:'Song', artist:'Artist', album:'Album'})
  assert.equal(artwork.length, 1)
  const src = artwork[0].src
  assert.match(src, /^blob:/)
  assert.notEqual(src, media.currentSrc)
  assert.equal(resolveObjectURL(src).type, 'image/png')
  assert.deepEqual([...new Uint8Array(await resolveObjectURL(src).arrayBuffer())], [1,2,3])
  api.dock(true)
  await api.share()
  owner.publish('Updated', 'Artist', 'Album', 'https://example.invalid/art')
  assert.equal(resolveObjectURL(src), undefined)
  assert.equal(session.metadata.artwork, undefined)
  await api.share()
  api.clear(media)
  assert.equal(open(true), undefined)
  await api.share()
  assert.deepEqual(shares, [{text:'Song'},{text:'Updated'}])
  assert.equal(session.metadata, null)
  assert.equal(handlers.nexttrack, null)
})

test('the packaged player routes supported actions to the queue and follows its clock', () => {
  const {media, calls, open, handlers, session, emit} = songFixture()
  media.__bluefinOutputOwner = {}
  const owner = open(true, 20)
  assert.deepEqual(session.position, {duration:110, position:22, playbackRate:1})
  handlers.play()
  handlers.pause()
  handlers.previoustrack()
  handlers.nexttrack()
  handlers.seekto({seekTime:37})
  handlers.seekbackward({seekOffset:50})
  handlers.seekforward({seekOffset:8})
  handlers.seekforward()
  handlers.seekto({seekTime:200})
  handlers.seekto({seekTime:NaN})
  handlers.seekto({seekTime:'23'})
  handlers.seekforward({seekOffset:-3})
  handlers.seekbackward({seekOffset:Infinity})
  handlers.stop()
  assert.deepEqual(calls, [['play',0],['pause',0],['previoustrack',0],['nexttrack',0],
    ['seek',37],['seek',20],['seek',30],['seek',37],['seek',110],['stop',0]])
  assert.equal(media.currentTime, 2)
  media.currentTime = 4.5
  emit('timeupdate')
  assert.equal(session.position.position, 24.5)
  media.playbackRate = 1.25
  emit('ratechange')
  assert.equal(session.position.playbackRate, 1.25)
  media.paused = true
  emit('pause')
  assert.equal(session.playbackState, 'paused')
  media.paused = false
  emit('playing')
  assert.equal(session.playbackState, 'playing')
  media.currentTime = 110
  emit('seeked')
  assert.equal(session.position.position, 110)
  media.duration = Infinity
  emit('durationchange')
  handlers.seekto({seekTime:5})
  assert.equal(calls.length, 10)
  assert.equal(session.position, undefined)
  owner.close()
  assert.equal(session.playbackState, 'none')
})

test('the same decoder can switch tracks without stale actions, artwork, or metadata', () => {
  const {media, calls, open, handlers, session, emit} = songFixture()
  media.__bluefinOutputOwner = {}
  const first = open(true)
  first.publish('Old', 'Old artist', '', new Uint8Array([8]))
  const url = session.metadata.artwork[0].src
  const lateNext = handlers.nexttrack
  media.__bluefinOutputOwner = {}
  lateNext()
  assert.equal(session.metadata, null)
  assert.equal(resolveObjectURL(url), undefined)
  const second = open(true, 0, false)
  second.publish('Selected', 'Artist', 'Album')
  first.publish('Late', 'Late', 'Late')
  first.close()
  lateNext()
  assert.deepEqual(calls, [])
  assert.equal(session.metadata.title, 'Selected')
  assert.equal(handlers.previoustrack, null)
  assert.equal(handlers.nexttrack, null)
  handlers.play()
  assert.deepEqual(calls, [['play',0]])
  delete media.__bluefinOutputOwner
  emit('emptied')
  assert.equal(session.metadata, null)
  assert.equal(handlers.play, null)
  assert.equal(session.position, undefined)
})

test('a saved movie callback and a late song binding cannot take over a new selection', () => {
  const {api, browser, element, media, handlers, open, session} = songFixture()
  browser.bluefinPlaying = api.attach
  const movie = element()
  api.attach(movie, 'Movie', '', true)
  const oldPause = handlers.pause
  api.attach(media, 'Unverified', '', false)
  open().publish('Song', '', '')
  oldPause()
  assert(!movie.paused)
  api.attach(movie, 'Next movie', '', true)
  assert.equal(open(), undefined)
  assert.equal(session.metadata.title, 'Next movie')
  handlers.pause()
  assert(movie.paused)
  api.clear(movie)
})

test('retiring media, leaving the page or changing selection retires all saved callbacks', () => {
  for (const event of ['bluefin-retire-media','pagehide','select','error','disconnect','video']) {
    const {browser, api, element, media, calls, open, handlers, session, emit} = songFixture()
    api.attach(media, 'Local file', '', false)
    const owner = open()
    owner.publish('Tag', '', '', new Uint8Array([1]))
    const url = session.metadata.artwork[0].src
    const old = Object.values(handlers)
    if (event === 'select') api.attach(element(), 'Movie', '', true)
    else if (event === 'error') media.error = {code:4}
    else if (event === 'disconnect') media.isConnected = false
    else if (event === 'video') media.videoWidth = 100
    else browser.dispatchEvent(new Event(event))
    emit('loadedmetadata')
    for (const callback of old) callback({seekTime:10})
    owner.publish('Stale', 'Artist', 'Album')
    assert.deepEqual(calls, [])
    assert.equal(resolveObjectURL(url), undefined)
    assert.equal(session.metadata?.title, event === 'select' ? 'Movie' : undefined)
    assert.equal(handlers.nexttrack, null)
    if (event !== 'select') {
      assert.equal(session.position, undefined)
      assert.equal(session.playbackState, 'none')
      assert(!api.canShare())
    }
  }
})

test('untrusted tags, unsupported actions and unavailable APIs leave playback usable', () => {
  const {browser, open, session, calls, handlers} = songFixture()
  const register = session.setActionHandler
  session.setActionHandler = (name, run) => {
    if (name === 'stop' || !run && name === 'pause') throw Error('unsupported')
    register(name, run)
  }
  session.setPositionState = () => { throw Error('unsupported') }
  const owner = open()
  for (const text of ['file:///private/tag', 'blob:secret', 'https://example.invalid/', 'C:\\Music\\track',
    'song\nkey', 'token=private', '00000000-0000-0000-0000-000000000001']) {
    owner.publish(text, text, text)
    assert.deepEqual({...session.metadata}, {title:'Bluefin', artist:'', album:''})
  }
  browser.MediaMetadata = class {
    constructor(tags) {
      if (tags.artwork) throw Error('text only')
      Object.assign(this, tags)
    }
  }
  owner.publish('Title', 'Artist', 'Album', new Uint8Array([1]))
  assert.equal(session.metadata.title, 'Title')
  assert.equal(handlers.stop, undefined)
  handlers.nexttrack()
  owner.close()
  handlers.pause()
  assert.deepEqual(calls, [['nexttrack',0]])
  assert.equal(session.metadata, null)
  delete browser.navigator.mediaSession
  const without = open()
  without.publish('Tags', 'Artist', 'Album')
  without.close()
})
