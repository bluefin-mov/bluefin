// Run against a packaged site and a synthetic local clip. No external server.
// Usage: node tests/room-cache.mjs <site> <clip> [--baseline] [--hold-room | --timing-off | --timing-on [--motion]]
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync,existsSync} from 'node:fs'
import {resolve,join,extname} from 'node:path'
const {chromium} = createRequire(import.meta.url)('playwright')
const root = resolve(process.argv[2]), file = resolve(process.argv[3])
const baseline = process.argv.includes('--baseline')
const holdRoom = process.argv.includes('--hold-room')
const motion = process.argv.includes('--motion')
const origin = 'https://bluefin.mov'
const rules = readFileSync(join(root,'_headers'),'utf8').split('\n')
const headers = {}
for (const rule of rules.slice(1)) {
  if (!rule.startsWith('  ')) break
  const at = rule.indexOf(':')
  headers[rule.slice(2,at)] = rule.slice(at+1).trim()
}
const mime = {'.js':'text/javascript','.html':'text/html','.css':'text/css','.json':'application/json','.svg':'image/svg+xml'}
const browser = await chromium.launch({args:[
  '--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=vulkan','--enable-webgl',
  '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface'
]})
const timing = process.argv.slice(4).find(v=>v.startsWith('--timing-'))?.slice(9)
async function run() {
  assert(timing === undefined || ['on', 'off'].includes(timing))
  assert(!motion || (timing === 'on' && !baseline), '--motion requires --timing-on without --baseline')
  const context = await browser.newContext({serviceWorkers:'block', viewport:{width:390,height:844}, deviceScaleFactor:3, isMobile:true, hasTouch:true})
  const page = await context.newPage()
  const errors = []
  page.on('pageerror', e=>errors.push(e.message))
  page.on('console', message=>{if(message.type()==='error' && !message.text().includes('ERR_FAILED')) console.error(message.text().slice(0,250))})
  await context.route('**/*', route=>{
    const url = new URL(route.request().url())
    const path = join(root,url.pathname==='/'?'index.html':url.pathname)
    if(url.origin!==origin || !existsSync(path)) return route.abort()
    return route.fulfill({path,headers,contentType:mime[extname(path)]||'application/octet-stream'})
  })
  const cdp = await context.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{protocol:'ctap2',ctap2Version:'ctap2_1',transport:'internal',hasResidentKey:true,hasUserVerification:true,isUserVerified:true,hasPrf:true,hasHmacSecret:true}})
  await page.goto(origin,{waitUntil:'domcontentloaded',timeout:60000})
  console.log('Passkey page ready')
  for(let i=0;i<2 && await page.locator('#gate').count();i++) {
    await page.locator('#unlock').click()
    await page.waitForFunction(()=>!document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
  }
  await page.waitForFunction(()=>typeof bluefinPreferences!=='undefined')
  console.log('Disposable passkey ready')
  await page.locator('canvas').first().waitFor({state:'visible'})
  await page.evaluate(mode=>bluefinPreferences.setItem('bluefin.gpui.rooms',mode),timing ?? 'on')
  const picker = page.waitForEvent('filechooser')
  await page.touchscreen.tap(169,32)
  await (await picker).setFiles(file)
  console.log('Synthetic clip selected')
  await page.waitForTimeout(1200)
  if (timing) {
    const {measurePlayback} = await import('./measure-playback.mjs')
    await measurePlayback(page, cdp, timing, baseline, motion)
    assert.deepEqual(errors, [])
    return
  }
  // Hold only the first real room completion. All movie decode work, media
  // controls and subsequent submissions run through the packaged player.
  if (holdRoom) {
    await page.evaluate(() => {
      const begin = GPUCommandEncoder.prototype.beginRenderPass
      const done = GPUQueue.prototype.onSubmittedWorkDone
      let armed = true, drawing = false, held = 0
      GPUCommandEncoder.prototype.beginRenderPass = function(desc) {
        if (desc.label === 'Room and screen') drawing = true
        return begin.apply(this, arguments)
      }
      GPUQueue.prototype.onSubmittedWorkDone = function() {
        const completion = done.apply(this, arguments)
        if (!drawing || !armed || held >= 2) return completion
        if (!document.querySelector('#bf-room[data-warming]')) {
          drawing = false
          return completion
        }
        held++
        armed = false
        drawing = false
        return completion.then(() => new Promise(resolve => {
          window.releaseRoom = () => {
            delete window.releaseRoom
            armed = true
            drawing = false
            resolve()
          }
        }))
      }
    })
  }
  async function verifyHandoff(first) {
    if (!holdRoom) return
    await page.waitForFunction(() => !!window.releaseRoom, null, {timeout:45000})
    const state = await page.evaluate(async () => {
      const room = document.querySelector('#bf-room')
      const video = document.querySelector('video[src^="blob:"]')
      const at = video.currentTime
      await new Promise(resolve => setTimeout(resolve, 450))
      const r = video.getBoundingClientRect()
      const style = getComputedStyle(video)
      return {
        decoderVisible: video.isConnected && !video.paused &&
          r.width >= innerWidth - 1 && r.height >= innerHeight - 1 &&
          style.visibility === 'visible' && style.opacity === '1',
        advanced: video.currentTime - at,
        ready: room.hasAttribute('data-ready'),
        waiting: room.hasAttribute('data-warming') && !room.hasAttribute('data-interior'),
        canvasHidden: getComputedStyle(room.querySelector('canvas')).opacity === '0'
      }
    })
    assert(state.decoderVisible && state.advanced > 0, JSON.stringify(state))
    assert(state.waiting && state.canvasHidden, JSON.stringify(state))
    assert.equal(state.ready, !first, 'Keep the active controls until GPU completion')
    await page.evaluate(() => window.releaseRoom())
  }
  await page.touchscreen.tap(74,360)
  await page.waitForFunction(()=>[...document.querySelectorAll('video')].some(v=>v.src.startsWith('blob:') && v.videoWidth && v.currentTime>.1))
  await verifyHandoff(true)
  await page.waitForSelector('#bf-room[data-ready]',{timeout:60000})
  await page.locator('#bf-room [data-key=room-0]').evaluate(button=>button.click())
  await verifyHandoff(false)
  await page.waitForSelector('#bf-room[data-ready][data-interior="0"]',{timeout:45000})
  if (holdRoom) {
    assert.equal(await page.locator('video[data-room-warming],#bf-room[data-warming]').count(), 0)
    console.log('The decoder advanced during both held room submissions')
    return
  }
  console.log('Room driver',await page.locator('#bf-room').evaluate(e=>({room:e.dataset.interior,driver:e.querySelector('canvas').dataset.renderer})))
  await page.waitForSelector('#bf-room[data-ready][data-interior="0"] canvas[data-renderer="webgpu"]',{timeout:1500})
  await page.waitForTimeout(5500)
  const sample = await page.locator('video[src^="blob:"]').first().evaluate(async video=>{
    const canvas=document.querySelector('#bf-room canvas')
    const original=GPUCommandEncoder.prototype.beginRenderPass
    let rooms=0,movies=0,released=0
    const originalDestroy=GPUTexture.prototype.destroy
    GPUTexture.prototype.destroy=function(){released++;return originalDestroy.call(this)}
    GPUCommandEncoder.prototype.beginRenderPass=function(descriptor){
      if(descriptor.label==='Room and screen') rooms++
      if(descriptor.label==='Native full-resolution movie') movies++
      return original.call(this,descriptor)
    }
    const measure=async ms=>{
      rooms=movies=0
      const time=video.currentTime
      const size=[canvas.width,canvas.height,video.videoWidth,video.videoHeight]
      await new Promise(resolve=>setTimeout(resolve,ms))
      return {rooms,movies,advanced:video.currentTime-time,size,after:[canvas.width,canvas.height,video.videoWidth,video.videoHeight]}
    }
    try {
      const steady=await measure(2200)
      canvas.dispatchEvent(new WheelEvent('wheel',{deltaY:-5,bubbles:true,cancelable:true}))
      const moved=await measure(650)
      const settled=await measure(1800)
      document.querySelector('#bf-room [data-key=fade]').click()
      const relit=await measure(1400)
      const lightSettled=await measure(1800)
      const priorReleased=released
      document.querySelector('#bf-room [data-key=room-10]').click()
      const start=performance.now()
      while (document.querySelector('#bf-room').dataset.interior!=='5') {
        if(performance.now()-start>30000) throw Error('Penthouse did not finish loading')
        await new Promise(resolve=>setTimeout(resolve,30))
      }
      const switched=await measure(1200)
      switched.released=released-priorReleased
      return {steady,moved,settled,relit,lightSettled,switched}
    } finally {
      GPUCommandEncoder.prototype.beginRenderPass=original
      GPUTexture.prototype.destroy=originalDestroy
    }
  })
  console.log('Production Den room cache',baseline?'baseline':'candidate',JSON.stringify(sample))
  for(const phase of ['steady','settled','lightSettled']) {
    assert(sample[phase].advanced>1,'Decoder must continue playing during room measurement')
    if(baseline) {
      assert.equal(sample[phase].movies,0)
      assert(sample[phase].rooms>=4,'Baseline must shade the complete room for each decoded picture')
    } else {
      assert(sample[phase].movies>=4,'Presented pictures must use the full-resolution movie pass')
      assert(sample[phase].rooms<=2,'A stationary Den must reuse room references across decoded pictures')
    }
    assert.deepEqual(sample[phase].after,sample[phase].size,'Caching must retain exact drawable and source dimensions')
  }
  assert(sample.moved.rooms>0,'Camera changes must invalidate the room references')
  assert(sample.relit.rooms>0,'A room light change must invalidate the lighting references')
  assert(sample.switched.rooms>0 && sample.switched.movies===0,'An animated room must use the complete renderer')
  if(!baseline) {
    assert(sample.switched.released>=6,'Leaving the cached room must release its color, depth and aperture textures immediately')
    // A seated OLED uses the same decoder for the browser plane and the
    // lighting texture. A camera gesture must restore texture presentation.
    const decoder = await page.locator('video[src^="blob:"]').first().elementHandle()
    const projected = () => page.waitForFunction(v => {
      const room = document.querySelector('#bf-room')
      const rect = v.getBoundingClientRect()
      return v.isConnected && v.hasAttribute('data-room-plane') &&
        rect.width > 0 && rect.height > 0 && !room.hasAttribute('data-composite') &&
        !room.hasAttribute('data-display-only')
    }, decoder, {timeout:5000})
    await projected()
    await page.locator('#bf-room canvas').evaluate(canvas =>
      canvas.dispatchEvent(new WheelEvent('wheel',{deltaY:-5,bubbles:true,cancelable:true})))
    await page.waitForFunction(v => v.isConnected && !v.hasAttribute('data-room-plane') &&
      document.querySelector('#bf-room[data-offset]'), decoder, {timeout:5000})
    await page.locator('#bf-room [data-key=home]').evaluate(button=>button.click())
    await projected()
    assert(await decoder.evaluate(v=>!v.paused && v.currentTime>0))
  }
  assert.deepEqual(errors,[])
}
try {await run()} finally {await browser.close()}
