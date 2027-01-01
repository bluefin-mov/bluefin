import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import vm from 'node:vm'

const source = path => readFileSync(new URL(path, import.meta.url), 'utf8')
const { streamOptions, watchDecoder } = await import(
  'data:text/javascript;base64,' + Buffer.from(source('../site/streams.js')).toString('base64')
)

function fixture({direct=true, hdr=true, supported=true, connection}={}) {
  const video = {
    hasAttribute: key => direct && key === 'data-bluefin-direct',
    canPlayType: () => supported ? 'probably' : ''
  }
  const host = {
    navigator: {connection, mediaCapabilities:{async decodingInfo() {
      return {supported:true, smooth:true, powerEfficient:true}
    }}},
    MediaSource:{isTypeSupported: () => supported},
    matchMedia: () => ({matches:hdr}),
    document:{querySelector: () => video}, bluefinStreamOptions:streamOptions,
    setTimeout, clearTimeout, addEventListener() {}
  }
  const code = source('../../bluefin-universal/web-player.js').replace(/\bexport /g,'')
  vm.runInNewContext(code + '\nglobalThis.probe = browserPlaybackCapabilities; globalThis.editions = browserEditionCapabilities',host)
  return {video,host}
}

test('native file probes preserve 4K HDR, fractional HFR and coalesce equivalent editions', async () => {
  const {host} = fixture()
  const clip = {contentType:'video/mp4; codecs="hvc1.2.4.L156.B0"', width:3840, height:2160,
    framerate:119.88, bitrate:96000000, colorGamut:'rec2020', transferFunction:'hlg'}
  let calls = 0
  host.navigator.mediaCapabilities.decodingInfo = async ({type,video}) => {
    ++calls
    if (type !== 'file' || video.width !== 3840 || video.height !== 2160 ||
        video.bitrate !== clip.bitrate || video.transferFunction !== 'hlg') throw Error()
    if (video.framerate === 90) return new Promise(() => {})
    if (video.framerate === 48) throw Error()
    return {supported:true, smooth:video.framerate <= 120, powerEfficient:video.framerate===119.88}
  }
  const configs = [clip,clip,null,...[60,144,90,48].map(framerate=>({...clip,framerate}))]
  assert.deepEqual(JSON.parse(await host.editions(JSON.stringify(configs))),
    ['efficient','efficient',null,'smooth','strained',null,null])
  assert.equal(calls,5)
  assert.equal(await host.editions(JSON.stringify(Array(33).fill(clip))), '[]')
  assert.equal(calls,5)
})

test('HDR needs a capable display, decoder and direct native plane',async () => {
  for (const setup of [{hdr:false},{direct:false},{supported:false},{}]) {
    const {video,host} = fixture(setup)
    const expected = !Object.keys(setup).length
    assert.equal(streamOptions(video,host).videoPreference.preferHDR,expected)
    const caps = JSON.parse(await host.probe())
    assert.equal(!!caps.hevcPq,expected)
    assert.equal(!!caps.dolbyVision5,expected)
  }
  const {host} = fixture()
  host.navigator.mediaCapabilities.decodingInfo = async () => ({supported:true,smooth:false})
  const slow = JSON.parse(await host.probe())
  assert.equal(!!slow.dolbyVision5,false)
  assert.equal(!!slow.efficientUhd,false)
})

test('constrained startup yields to measured throughput without forcing tracks or levels',async () => {
  const {video,host} = fixture({connection:{saveData:true,downlink:0.6}})
  const options = streamOptions(video,host)
  assert.equal(options.abrEwmaDefaultEstimate,360000)
  assert.equal(options.preserveManualLevelOnError,true)
  assert.equal(options.videoPreference.preferHDR,false)
  assert.equal(JSON.parse(await host.probe()).budget,390000)
  assert.equal(options.startLevel,0)
  for (const key of ['audioPreference','subtitlePreference','startPosition']) {
    assert.equal(options[key],undefined)
  }
  host.navigator.connection = {downlink:20}
  const fast = streamOptions(video,host)
  assert.equal(fast.startLevel,undefined)
  assert.equal(fast.capLevelToPlayerSize,false)
  assert.equal(fast.abrEwmaDefaultEstimate,12000000)
  assert.equal(JSON.parse(await host.probe()).budget,undefined)
})

test('decoder backoff recovers after healthy playback and respects manual choices and caps',() => {
  let handler, frames=0, drops=0
  const video={getVideoPlaybackQuality:()=>({totalVideoFrames:frames,droppedVideoFrames:drops})}
  const hls={autoLevelEnabled:true,autoLevelCapping:-1,audioTrack:3,subtitleTrack:1,
    on(_,fn){handler=fn}}
  watchDecoder(video,hls,{FRAG_CHANGED:'changed'})
  function advance(lost=0) {
    frames+=120; drops+=lost
    handler('changed',{frag:{type:'main',level:4}})
  }
  advance(); advance(30)
  assert.equal(hls.autoLevelCapping,-1)
  advance(24)
  assert.equal(hls.autoLevelCapping,3)
  for(let i=0;i<4;i++) advance()
  assert.equal(hls.autoLevelCapping,-1)
  hls.autoLevelEnabled=false
  advance(45); advance(45); advance(45)
  assert.equal(hls.autoLevelCapping,-1)
  hls.autoLevelEnabled=true
  hls.autoLevelCapping=2
  for(let i=0;i<7;i++) advance()
  assert.equal(hls.autoLevelCapping,2)
  assert.equal(hls.audioTrack,3)
  assert.equal(hls.subtitleTrack,1)
})

test('overlapping decoder probes share work but route and display limits stay live', async () => {
  const {host, video} = fixture()
  let calls = 0
  host.navigator.mediaCapabilities.decodingInfo = async () => {
    ++calls
    return {supported:true, smooth:true}
  }
  const [a,b] = await Promise.all([host.probe(),host.probe()])
  assert.equal(a,b)
  assert.equal(calls,10)
  host.navigator.connection = {saveData:true, downlink:0.6}
  assert.equal(JSON.parse(await host.probe()).budget,390000)
  assert.equal(calls,10)
  video.hasAttribute = () => false
  assert.equal(JSON.parse(await host.probe()).hevcPq,undefined)
  assert.equal(calls,13)
})
