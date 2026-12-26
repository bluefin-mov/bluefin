// Opt-in decoding integration with generated local HLS, no account or library.
// Usage: node tests/browser-hls-recovery.mjs <directory containing media.m3u8>
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
import {resolve,basename,extname} from 'node:path'
const {chromium}=createRequire(import.meta.url)('playwright')
const fixture=resolve(process.argv[2])
const origin='https://playback.example'
const browser=await chromium.launch({args:['--autoplay-policy=no-user-gesture-required']})
try {
  const page=await browser.newPage()
  const errors=[]
  page.on('pageerror',error=>errors.push(error.message))
  await page.route('**/*',route=>{
    const url=new URL(route.request().url())
    assert.equal(url.origin,origin)
    if(url.pathname==='/')return route.fulfill({contentType:'text/html',body:'<video id="media" muted playsinline></video><span id="media-status"></span>'})
    if(url.pathname==='/binding.js')return route.fulfill({contentType:'text/javascript',body:readFileSync(new URL('../web-player.js',import.meta.url),'utf8')})
    assert.equal(url.pathname,'/'+basename(url.pathname))
    const type=extname(url.pathname)==='.m3u8'?'application/vnd.apple.mpegurl':'video/mp4'
    return route.fulfill({contentType:type,body:readFileSync(resolve(fixture,url.pathname.slice(1)))})
  })
  await page.addInitScript(()=>{
    let generation=0
    Object.defineProperty(navigator,'serviceWorker',{value:{controller:{scriptURL:location.origin+'/media-worker.js',postMessage(message,[port]){
      port.postMessage({ok:true,generation:++generation,route:'/media.m3u8',cleared:true})
    }}}})
  })
  await page.goto(origin)
  await page.addScriptTag({path:new URL('../../bluefin-gpui/vendor/hls/hls.min.js',import.meta.url).pathname})
  await page.evaluate(async()=>{
    const NativeHls=Hls
    window.actions=[]
    globalThis.Hls=class extends NativeHls {
      constructor(config){super(config);window.decoder=this}
      startLoad(position,...rest){actions.push(position);return super.startLoad(position,...rest)}
    }
    globalThis.bluefinUseHls=()=>true
    window.binding=await import('/binding.js')
    window.owner=await binding.startMedia(location.origin,'',JSON.stringify({hls:true,selection:{position:3},offset:0}),false)
  })
  await page.waitForFunction(()=>document.querySelector('video').currentTime>4,null,{timeout:20000})
  async function interrupt(){
    return page.evaluate(()=>{
      const video=document.querySelector('video'),at=video.currentTime
      decoder.trigger(Hls.Events.ERROR,{type:Hls.ErrorTypes.NETWORK_ERROR,fatal:true,response:{code:503}})
      const state=JSON.parse(binding.sampleMedia(owner))
      return {at,failed:state.failed,restart:actions.at(-1)}
    })
  }
  const first=await interrupt()
  assert.equal(first.failed,false)
  assert(Math.abs(first.restart-first.at)<0.1)
  await page.waitForFunction(before=>document.querySelector('video').currentTime>before+32,first.at,{timeout:42000})
  const second=await interrupt()
  assert.equal(second.failed,false)
  assert(Math.abs(second.restart-second.at)<0.1)
  await page.waitForFunction(before=>document.querySelector('video').currentTime>before+1,second.at,{timeout:10000})
  const result=await page.evaluate(()=>{
    const video=document.querySelector('video'),quality=video.getVideoPlaybackQuality()
    return {position:video.currentTime,paused:video.paused,frames:quality.totalVideoFrames,dropped:quality.droppedVideoFrames,failed:JSON.parse(binding.sampleMedia(owner)).failed}
  })
  assert.equal(result.failed,false)
  assert.equal(result.paused,false)
  assert(result.frames>100)
  assert.deepEqual(errors,[])
  await page.evaluate(()=>binding.stopMedia(owner))
  console.log(JSON.stringify({first,second,result,errors}))
}finally {await browser.close()}
