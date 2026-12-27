// Opt-in decoding integration with generated local HLS, no account or library.
// Usage: node tests/browser-hls-recovery.mjs <directory containing media.m3u8> [chromium|webkit]
// Or: node tests/browser-hls-recovery.mjs --synthetic [chromium|webkit] [--without-worker]
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync,mkdtempSync,writeFileSync,rmSync,mkdirSync} from 'node:fs'
import {resolve,basename,extname,join} from 'node:path'
import {tmpdir} from 'node:os'
import {execFileSync} from 'node:child_process'
const engines=createRequire(import.meta.url)('playwright')
const synthetic=process.argv[2]==='--synthetic'
const engine=process.argv[3]||'chromium'
const withoutWorker=process.argv.includes('--without-worker')
assert(['chromium','webkit'].includes(engine),'Choose chromium or webkit')
const temporary=synthetic?mkdtempSync(join(tmpdir(),'bluefin-hls-regression-')):null
const fixture=temporary||resolve(process.argv[2])
if(synthetic){
  // A 280 s timeline puts the resume point well beyond the first fragment.
  // Both variants use the same GOP grid and independent H.264/AAC TS segments.
  for(const [name,width,rate] of [['low',320,'100k'],['high',640,'650k']]){
    const dir=join(fixture,name);mkdirSync(dir)
    execFileSync(process.env.FFMPEG||'ffmpeg',['-v','error','-f','lavfi','-i',
      `testsrc2=size=${width}x${width*9/16}:rate=6`,'-f','lavfi','-i','sine=frequency=440:sample_rate=48000',
      '-t','280','-c:v','libx264','-preset','ultrafast','-pix_fmt','yuv420p','-b:v',rate,'-maxrate',rate,
      '-bufsize',rate,'-g','12','-keyint_min','12','-sc_threshold','0','-c:a','aac','-b:a','48k','-ac','2',
      '-f','hls','-hls_time','2','-hls_playlist_type','vod','-hls_flags','independent_segments',
      '-hls_segment_filename',join(dir,'part-%03d.ts'),join(dir,'index.m3u8')],{stdio:'inherit'})
  }
  writeFileSync(join(fixture,'media.m3u8'),'#EXTM3U\n#EXT-X-VERSION:3\n'+
    '#EXT-X-STREAM-INF:BANDWIDTH=170000,RESOLUTION=320x180,CODECS="avc1.42c00c,mp4a.40.2"\nlow/index.m3u8\n'+
    '#EXT-X-STREAM-INF:BANDWIDTH=730000,RESOLUTION=640x360,CODECS="avc1.42c01e,mp4a.40.2"\nhigh/index.m3u8\n')
}
const origin='https://playback.example'
const browser=await engines[engine].launch(engine==='chromium'?{args:['--autoplay-policy=document-user-activation-required']}:undefined)
try {
  const page=await browser.newPage()
  const errors=[],segments=[],workers=[]
  page.on('worker',worker=>workers.push(worker.url()))
  let stallResolve,stalled=false
  const gate=new Promise(done=>{stallResolve=done})
  page.on('pageerror',error=>errors.push(error.message))
  await page.route('**/*',async route=>{
    const url=new URL(route.request().url())
    assert.equal(url.origin,origin)
    if(url.pathname==='/')return route.fulfill({headers:{'Content-Security-Policy':readFileSync(new URL('../../bluefin-gpui/site/_headers',import.meta.url),'utf8').match(/Content-Security-Policy: (.+)/)[1]},contentType:'text/html',body:'<button>Resume</button><video id="media" playsinline></video><span id="media-status"></span>'})
    if(url.pathname==='/hls.min.js')return route.fulfill({contentType:'text/javascript',body:readFileSync(new URL('../../bluefin-gpui/vendor/hls/hls.min.js',import.meta.url),'utf8')})
    if(url.pathname==='/binding.js')return route.fulfill({contentType:'text/javascript',body:readFileSync(new URL('../web-player.js',import.meta.url),'utf8')})
    if(url.pathname==='/stream-options.js')return route.fulfill({contentType:'text/javascript',body:readFileSync(new URL('../../bluefin-gpui/site/streams.js',import.meta.url),'utf8')})
    const file=resolve(fixture,'.'+url.pathname)
    assert(file.startsWith(fixture+'/'),'Fixture request escaped its directory')
    if(!synthetic)assert.equal(url.pathname,'/'+basename(url.pathname))
    const suffix=extname(url.pathname)
    if(suffix==='.ts'){
      segments.push(url.pathname)
      if(synthetic&&!stalled){stalled=true;await gate}
    }
    const type=suffix==='.m3u8'?'application/vnd.apple.mpegurl':suffix==='.ts'?'video/mp2t':'video/mp4'
    return route.fulfill({contentType:type,body:readFileSync(file)})
  })
  await page.addInitScript(withoutWorker=>{
    if(withoutWorker)globalThis.Worker=class {constructor(){throw Error('Worker unavailable in this test')}}
    let generation=0
    Object.defineProperty(navigator,'serviceWorker',{value:{controller:{scriptURL:location.origin+'/media-worker.js',postMessage(message,[port]){
      port.postMessage({ok:true,generation:++generation,route:'/media.m3u8',cleared:true})
    }}}})
  },withoutWorker)
  await page.goto(origin)
  await page.addScriptTag({url:origin+'/hls.min.js'})
  const capability=await page.evaluate(()=>({hls:Hls.isSupported(),mediaSource:typeof MediaSource!=='undefined',managedMediaSource:typeof ManagedMediaSource!=='undefined',h264:document.querySelector('video').canPlayType('video/mp4; codecs="avc1.42E01E,mp4a.40.2"')}))
  assert(capability.hls,JSON.stringify({engine,capability,error:'Runtime lacks HLS MediaSource decoding'}))
  const bookmark=synthetic?233.4:3
  await page.evaluate(async({position,paired})=>{
    const NativeHls=Hls
    window.actions=[];window.bufferedLevels=[];window.decoderErrors=[]
    globalThis.Hls=class extends NativeHls {
      constructor(config){super(config);window.decoder=this;
        this.on(NativeHls.Events.FRAG_BUFFERED,(_,data)=>bufferedLevels.push(data.frag.level))
        this.on(NativeHls.Events.ERROR,(_,data)=>decoderErrors.push({fatal:data.fatal,type:data.type,details:data.details}))
      }
      startLoad(position,...rest){actions.push(position);return super.startLoad(position,...rest)}
    }
    globalThis.bluefinUseHls=()=>true
    const {streamOptions}=await import('/stream-options.js')
    globalThis.bluefinStreamOptions=streamOptions
    window.binding=await import('/binding.js')
    // Exercise an audible, user-initiated start. Planning and registering
    // a linked stream finish asynchronously, outside the input handler.
    window.prepared=new Promise((resolve,reject)=>{
      document.querySelector('button').onclick=async()=>{
        try {
          await new Promise(done=>setTimeout(done,1250))
          window.owner=await binding.startMedia(location.origin,'',JSON.stringify({
            hls:true,selection:{position},offset:0
          }),false,paired?'bluefin-mesh-v1:'+'a'.repeat(64):undefined)
          resolve()
        } catch(error) {reject(error)}
      }
    })
  },{position:bookmark,paired:synthetic})
  await page.getByRole('button',{name:'Resume'}).click()
  await page.evaluate(()=>window.prepared)
  assert.equal(await page.locator('video').evaluate(video=>video.muted),false)
  if(synthetic){
    await page.waitForFunction(()=>!!decoder.levels?.length,null,{timeout:15000})
    // Keep the first segment pending. The real binding must preserve its
    // owner and bookmark while the network is making no progress.
    for(let n=0;n<100&&!stalled;n++)await page.waitForTimeout(50)
    assert(stalled,'No resume segment request')
    await page.waitForTimeout(1500)
    const pending=await page.evaluate(()=>JSON.parse(binding.sampleMedia(owner)))
    assert.equal(pending.failed,false)
    assert.equal(pending.loaded,false)
    assert.match(segments[0],/^\/low\/part-11[67]\.ts$/,'Resume fetched the wrong variant or fragment')
    stallResolve()
    await page.waitForFunction(position=>document.querySelector('video').currentTime>position+.5,bookmark,{timeout:20000})
    assert.equal(workers.some(url=>url.startsWith('blob:'+origin+'/')),!withoutWorker,
      'HLS must use its bundled worker when available and decode inline when worker startup fails')
    const initial=await page.evaluate(()=>({position:document.querySelector('video').currentTime,levels:[...bufferedLevels]}))
    assert(initial.position<bookmark+8,'Resume started at the wrong playhead')
    assert.equal(initial.levels[0],0,'First decoded fragment must use the low variant')
    await page.waitForFunction(()=>bufferedLevels.includes(1),null,{timeout:20000})
    const abr=await page.evaluate(()=>({levels:[...bufferedLevels],automatic:decoder.autoLevelEnabled}))
    assert(abr.automatic,'Startup selection left ABR disabled')
    console.log(JSON.stringify({engine,capability,bookmark,initial,abr,initialNetworkStallMs:1500,segments:segments.slice(0,10)}))
  }
  await page.waitForFunction(position=>document.querySelector('video').currentTime>position+1,bookmark,{timeout:20000})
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
    return {position:video.currentTime,paused:video.paused,frames:quality.totalVideoFrames,dropped:quality.droppedVideoFrames,failed:JSON.parse(binding.sampleMedia(owner)).failed,decoderErrors}
  })
  assert.equal(result.failed,false)
  assert.equal(result.paused,false)
  assert(result.frames>100)
  assert.deepEqual(errors,[])
  await page.evaluate(()=>binding.stopMedia(owner))
  console.log(JSON.stringify({engine,first,second,result,errors,withoutWorker,workers:workers.length}))
}finally {await browser.close();if(temporary)rmSync(temporary,{recursive:true,force:true})}
