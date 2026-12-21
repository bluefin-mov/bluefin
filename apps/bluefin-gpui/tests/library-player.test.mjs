import test from 'node:test'
import assert from 'node:assert/strict'
import {libraryPlayer,libraryText} from '../site/library-player.js'

function fixture(){
  const host=new EventTarget()
  host.document=new EventTarget()
  const player=libraryPlayer(host)
  const offer=options=>{
    const wire=player.offer({title:'Example',credit:'Test library',id:'saved',kind:'audio',page:'https://library.example.org/',...options})
    assert.doesNotMatch(wire,/temporary|secret|blob:|\/files\/|private\.mp3/)
    return JSON.parse(wire)
  }
  const video=Object.assign(new EventTarget(),{
    dataset:{},setAttribute(){},removeAttribute(name){delete this[name]},
    pause(){this.paused=true},load(){this.reset=true},play(){this.paused=false;return Promise.resolve()}
  })
  return {host,offer,video,player}
}

test('GPUI receives display metadata and an opaque handle with no acquisition URL',async()=>{
  const {host,offer,video,player}=fixture()
  const url='https://library.example.org/files/1?temporary=secret'
  const [handle,id,title,kind]=offer({url})
  assert.deepEqual([id,title,kind],['saved','Example','audio'])
  const ended=host.bluefinLibraryEnded(handle)
  video.src=host.bluefinLibraryMedia(handle)
  assert.equal(video.src,url)
  host.bluefinLibraryAttach(handle,video)
  player.stopped(video)
  assert.equal(await ended,false)
  assert.throws(()=>host.bluefinLibraryMedia(handle))
  assert.throws(()=>offer({url:'http://example.org/stream'}))
})

test('active expiry stops a docked decoder and discards its file without touching a later player',async()=>{
  const {host,offer,video}=fixture()
  const file=new Blob(['test'],{type:'audio/mpeg'})
  const until=Date.now()+60000
  const [handle]=offer({files:[file,file],until,private:true})
  const ended=host.bluefinLibraryEnded(handle)
  const url=video.src=host.bluefinLibraryMedia(handle)
  host.bluefinLibraryAttach(handle,video)
  assert(video.disableRemotePlayback)
  video.dispatchEvent(new Event('ended'))
  assert.notEqual(video.src,url)
  await assert.rejects(fetch(url))
  const second=video.src
  const [other]=offer({url:'https://library.example.org/files/2'})
  const now=Date.now
  try {
    Date.now=()=>until+1
    host.document.dispatchEvent(new Event('visibilitychange'))
    assert.throws(()=>offer({files:[file],until}))
  } finally {Date.now=now}
  assert.equal(await ended,true)
  assert(video.paused&&video.reset&&!video.src)
  await assert.rejects(fetch(second))
  assert.throws(()=>host.bluefinLibraryMedia(handle))
  assert.equal(host.bluefinLibraryMedia(other),'https://library.example.org/files/2')
  host.bluefinLibraryRelease(other)
})

test('reader consumes text once and profile lock revokes every outstanding grant',async()=>{
  const {host,offer}=fixture()
  const signal=new AbortController().signal
  const text=await libraryText(new Blob(['secret'],{type:'text/plain'}),signal)
  const [handle]=offer({kind:'text',text})
  assert.equal(host.bluefinLibraryText(handle),text)
  assert.equal(host.bluefinLibraryText(handle),undefined)
  const [other]=offer({kind:'scans',scans:['https://library.example.org/files/1.jpg']})
  const done=[handle,other].map(key=>host.bluefinLibraryEnded(key))
  host.dispatchEvent(new Event('bluefin-retire-media'))
  assert.deepEqual(await Promise.all(done),[true,true])
  await assert.rejects(host.bluefinLibraryPage(other,0))
  await assert.rejects(libraryText(new Blob(['<script/>'],{type:'text/html'}),signal))
})
