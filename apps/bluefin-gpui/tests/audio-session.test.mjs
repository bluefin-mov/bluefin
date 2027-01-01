import {test} from 'node:test'
import assert from 'node:assert/strict'
import {controls} from '../site/playback.js'

function fixture(type='auto') {
  const audio={type}
  const handlers={}
  const document=Object.assign(new EventTarget(),{hidden:false,getElementById(){return null}})
  const browser=Object.assign(new EventTarget(),{document,navigator:{audioSession:audio,mediaSession:{setActionHandler(name,fn){handlers[name]=fn}}}})
  const api=controls(browser)
  const video=Object.assign(new EventTarget(),{
    attributes:new Map(),isConnected:true,paused:false,readyState:4,currentTime:1,duration:90,playbackRate:1,plays:0,
    hasAttribute(name){return this.attributes.has(name)},
    getAttribute(name){return this.attributes.get(name)},
    setAttribute(name,value){this.attributes.set(name,value)},
    removeAttribute(name){this.attributes.delete(name)},
    webkitPresentationMode:'inline',
    pause(){this.paused=true;this.dispatchEvent(new Event('pause'))},
    play(){this.plays++;this.paused=false;return Promise.resolve()}
  })
  api.attach(video,'Test','',false)
  function pip(){video.setAttribute('data-bluefin-pip','active');video.setAttribute('data-native-player','pip');video.webkitPresentationMode='picture-in-picture';video.dispatchEvent(new Event('webkitpresentationmodechanged'))}
  function exit(){video.removeAttribute('data-bluefin-pip');video.removeAttribute('data-native-player');video.webkitPresentationMode='inline';video.dispatchEvent(new Event('webkitpresentationmodechanged'))}
  return {api,audio,browser,document,video,handlers,pip,exit}
}
test('only intentional PiP claims an automatic session and exit restores it',()=>{
  const f=fixture()
  assert.equal(f.audio.type,'auto')
  f.pip();assert.equal(f.audio.type,'playback')
  f.document.hidden=true;f.video.webkitPresentationMode='inline'
  f.document.dispatchEvent(new Event('visibilitychange'))
  assert.equal(f.audio.type,'playback')
  f.exit();assert.equal(f.audio.type,'auto')
})
test('clearing or replacing a decoder releases only its own audio choice',()=>{
  const f=fixture();f.pip();f.audio.type='play-and-record';f.api.clear(f.video)
  assert.equal(f.audio.type,'play-and-record')
  const g=fixture();g.pip();g.api.clear(g.video);assert.equal(g.audio.type,'auto')
})
test('explicit playback and capture sessions remain untouched',()=>{
  for(const type of ['playback','play-and-record','ambient','transient']){
    const f=fixture(type);f.pip();f.exit();f.api.clear(f.video);assert.equal(f.audio.type,type)
  }
})
test('OS, native PiP and MediaSession pauses never trigger an automatic play',()=>{
  const f=fixture();f.pip();f.document.hidden=true
  f.document.dispatchEvent(new Event('visibilitychange'));f.video.pause()
  f.handlers.pause();f.browser.dispatchEvent(new Event('pageshow'))
  assert(f.video.paused);assert.equal(f.video.plays,0)
})
test('absent and throwing AudioSession APIs preserve usable playback',()=>{
  for(const throwing of [false,true]){
    const f=fixture()
    if(throwing)Object.defineProperty(f.browser.navigator,'audioSession',{get(){throw Error('unsupported')}})
    else delete f.browser.navigator.audioSession
    f.pip();f.document.dispatchEvent(new Event('visibilitychange'));f.exit();f.api.clear(f.video)
    assert.equal(f.video.plays,0)
  }
})

test('a delayed WebKit PiP exit releases playback only after the decoder returns inline',()=>{
  const f=fixture()
  f.video.id='media'
  f.pip()
  f.document.hidden=true
  f.document.dispatchEvent(new Event('visibilitychange'))
  // WebKit can switch modes before the page returns. The presentation
  // listener keeps the ticket until the foreground exit check settles.
  f.video.webkitPresentationMode='inline'
  f.video.dispatchEvent(new Event('webkitpresentationmodechanged'))
  f.video.dispatchEvent(new Event('resize'))
  assert.equal(f.audio.type,'playback')
  f.document.hidden=false
  f.document.dispatchEvent(new Event('visibilitychange'))
  assert.equal(f.audio.type,'playback')
  // presentation::inline_only relays resize after removing the ticket.
  // WebKit need not send another presentation event.
  f.video.removeAttribute('data-bluefin-pip')
  f.video.removeAttribute('data-native-player')
  f.video.dispatchEvent(new Event('resize'))
  assert.equal(f.audio.type,'auto')
  assert.equal(f.video.paused,false)
  assert.equal(f.video.plays,0)
  f.api.clear(f.video)
})

test('only the selected decoder is eligible when the OS switches apps',()=>{
  const f=fixture()
  let stopped=0, removed=0
  const track={kind:'video',canvas:{},stop(){stopped++}}
  const projection={
    tagName:'VIDEO',id:'bf-room-output',srcObject:{getTracks:()=>[track]},
    hasAttribute(){return true},getAttribute(){return 'true'},setAttribute(){},
    muted:true,pause(){this.paused=true},remove(){removed++}
  }
  f.document.getElementById=id=>id==='bf-room-output'?projection:null
  f.video.autoPictureInPicture=true
  f.video.setAttribute('autopictureinpicture','')
  f.pip()
  assert.equal(stopped,1)
  assert.equal(removed,1)
  assert(projection.paused)
  assert.equal(projection.srcObject,null)
  assert(!f.video.hasAttribute('autopictureinpicture'))
  assert(!f.video.autoPictureInPicture)
  f.document.hidden=true
  f.document.dispatchEvent(new Event('visibilitychange'))
  assert.equal(f.video.webkitPresentationMode,'picture-in-picture')
  assert(!f.video.paused)
  assert.equal(stopped,1)
  f.api.clear(f.video)
})

test('other videos cannot take PiP and their tracks are not stopped',()=>{
  const f=fixture()
  const remote=Object.assign(new EventTarget(),{
    tagName:'VIDEO',autoPictureInPicture:true,disablePictureInPicture:false,
    srcObject:{getTracks(){throw Error('foreign stream inspected')}},
    hasAttribute(){return true},setAttribute(){}
  })
  f.document.querySelectorAll=()=>[remote]
  f.api.attach(f.video,'Movie','',false)
  assert(remote.disablePictureInPicture && !remote.autoPictureInPicture)
  remote.autoPictureInPicture=true
  remote.disablePictureInPicture=false
  const event=new Event('play')
  Object.defineProperty(event,'target',{value:remote})
  f.document.dispatchEvent(event)
  assert(remote.disablePictureInPicture && !remote.autoPictureInPicture)
  f.api.clear(f.video)
})
