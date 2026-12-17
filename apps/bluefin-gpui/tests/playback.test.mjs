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
