// Opt-in integration check. Contacts the approved Connect relays using
// disposable identities, synthetic video and a simulated microphone.
import {execFileSync} from 'node:child_process'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { existsSync, readFileSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
// Set BLUEFIN_LIVE_RELEASE=1 to exercise an already verified production build.
// Keep the local release manifest as a strict allowlist for first-party requests.
const live = process.env.BLUEFIN_LIVE_RELEASE === '1'
const root = resolve(process.argv[2])
const movie = execFileSync('ffmpeg', [
  '-loglevel','error','-f','lavfi','-i','testsrc2=size=320x240:rate=24',
  '-t','55','-c:v','libx264','-pix_fmt','yuv420p','-movflags','frag_keyframe+empty_moov',
  '-f','mp4','pipe:1'
], {maxBuffer: 8*1024*1024})
let origin = 'https://bluefin.mov'
const headers = {}
for (const line of readFileSync(join(root, '_headers'), 'utf8').split('\n').slice(1)) {
  if (!line.startsWith('  ')) break
  const colon = line.indexOf(':')
  headers[line.slice(2, colon)] = line.slice(colon + 1).trim()
}
const mime = { '.woff2':'font/woff2', '.webmanifest':'application/manifest+json', '.svg': 'image/svg+xml', '.js': 'text/javascript', '.html': 'text/html', '.css': 'text/css', '.png': 'image/png', '.json': 'application/json' }

import {createServer} from 'node:http'
const srv=createServer((req,res)=>{
 const u=new URL(req.url,'http://127.0.0.1')
 const path=u.pathname==='/'?'index.html':u.pathname.slice(1)
 const file=resolve(root,path)
 if(req.method!=='GET'||!path.endsWith('/room-mic.js')||!file.startsWith(root+'/')||!existsSync(file)){res.writeHead(404).end();return}
 res.writeHead(200,{...headers,'Content-Type':mime[extname(path)]||'application/octet-stream'}).end(readFileSync(file))
})
if(!live){
 await new Promise(resolve=>srv.listen(0,'127.0.0.1',resolve))
 origin='http://localhost:'+srv.address().port
 srv.unref()
}

async function openApp(page) {
  // Use the release's own CSP and browser CORS. Only the static origin is served from disk.
  await page.route(origin + '/**', route => {
    const req = route.request()
    const url = new URL(req.url())
    const path = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    if (req.method() !== 'GET' || url.search || req.postData() || req.headers().cookie ||
        req.headers().authorization) return route.abort()
    if (path === 'catalog/country' || /^catalog\/art\/(movie|tv)\/[1-9]\d{0,9}$/.test(path) || /^catalog\/watch\/(movie|tv)\/[1-9]\d{0,9}\/[A-Z]{2}$/.test(path)) {
      if (live) return route.continue()
      if (path === 'catalog/country') return route.fulfill({ body: 'US', contentType: 'application/octet-stream' })
      return route.fulfill({ status: 503, body: '' })
    }
    if (!existsSync(join(root, path))) return route.abort()
    if (live||path.endsWith("room-mic.js")) return route.continue()
    return route.fulfill({ path: join(root, path), headers, contentType: mime[extname(path)] || 'application/octet-stream' })
  })

  const cdp = await page.context().newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true,
    hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true, hasHmacSecret: true
  } })
  await page.goto(origin)
  for (let i = 0; i < 2; i++) {
    await page.locator('#unlock').click()
    await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    if (!await page.locator('#gate').count()) break
  }
  await page.locator('canvas').first().waitFor({state:'visible'})
  await page.waitForTimeout(2000)
}

const args=['--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader','--enable-webgl','--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface','--use-fake-ui-for-media-stream','--use-fake-device-for-media-stream','--disable-backgrounding-occluded-windows','--disable-renderer-backgrounding','--autoplay-policy=no-user-gesture-required']
const relays = new Set(JSON.parse(readFileSync(join(root,'mesh-policy.json'))).relays.map(r => new URL(r).hostname))
const errors=[]
const browser=await chromium.launch({args})
async function client(name){
 const ctx=await browser.newContext({serviceWorkers:'block',viewport:{width:390,height:844},isMobile:true,hasTouch:true,colorScheme:'dark'})
 await ctx.grantPermissions(['microphone'],{origin})
 const page=await ctx.newPage()
 page.on('pageerror',()=>errors.push('page error'))
 page.on('websocket',s=>{if(!relays.has(new URL(s.url()).hostname))errors.push('unexpected socket')})
 await page.addInitScript(()=>{
 window.samples=0;window.mics=[]
 const open=navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices)
 navigator.mediaDevices.getUserMedia=async opts=>{
  const s=await open(opts)
  window.mics.push(...s.getAudioTracks())
  return s
 }
 window.positions=[]
 if(window.GPUQueue){
   const write=GPUQueue.prototype.writeBuffer
   GPUQueue.prototype.writeBuffer=function(buffer,offset,src,...rest){
     if(src.byteLength===304){
       const values=new Float32Array(src.buffer,src.byteOffset,72)
       for(let i=52;i<72;i+=4) if(values[i+3]===1) window.positions.push([values[i],values[i+1]])
     }
     return write.call(this,buffer,offset,src,...rest)
   }
 }
 const uniform=WebGL2RenderingContext.prototype.uniform4f
 WebGL2RenderingContext.prototype.uniform4f=function(location,x,z,yaw,visible){
   if (visible===1) window.positions.push([x,z])
   return uniform.apply(this,arguments)
 }
 const create=BaseAudioContext.prototype.createBuffer
 BaseAudioContext.prototype.createBuffer=function(c,n,hz){
  if(hz===16000)window.samples+=n
  return create.apply(this,arguments)
 }
 })
 await openApp(page)
 const file=page.waitForEvent('filechooser')
 await page.touchscreen.tap(169,32)
 await (await file).setFiles({name:'Ocean.mp4',mimeType:'video/mp4',buffer:movie})
 await page.waitForTimeout(1800)
 await page.touchscreen.tap(95,366)
 const root=page.locator('#bf-room'),panel=page.locator('#bf-tv')
 await panel.waitFor({state:'visible'})
 const video=page.locator('video[src]').last()
 await video.evaluate(m=>{m.loop=true;m.pause()})
 await page.waitForTimeout(910)
 if(await panel.evaluate(e=>e.hasAttribute("data-away")))await panel.locator('.picture').tap()
 await panel.locator('.bar [data-action=room]').tap()
 await root.waitFor()
 await page.waitForFunction(()=>document.querySelector('#bf-room p')?.textContent==='')
 console.log(name,'ready')
 async function hit(k){
  await page.bringToFront()
  // Let the host recover its controls even when a background tab has
  // delayed the first animation frame until after the idle timeout.
  if (await root.evaluate(e=>e.hasAttribute('data-idle'))) await page.touchscreen.tap(185,350)
  await page.mouse.move(140,305)
  await page.mouse.move(168,311)
  const button = key => root.locator('[data-key='+key+']:visible').first()
  const drawer = k==='power' ? 'lighting' : ['near','far'].includes(k) ? 'view' : ''
  if(drawer) await button(drawer).tap()
  await button(k).tap()
  if(drawer) await button(drawer).tap()
 }
 await hit('party')
 const status=async()=>root.locator('output').textContent()
 return {page,ctx,hit,video,root,status}
}
try{
 const [a,b]=await Promise.all([client('host'),client('guest')])
 await b.root.locator('aside input').fill('invalid')
 await b.hit('join')
 await b.page.waitForFunction(()=>document.querySelector('#bf-room output').textContent.includes('Check the room code'))
 await a.hit('host')
 const check=async (p,selector)=>{
  try{await p.page.locator(selector).waitFor({timeout:31000})}
  catch(e){console.log("status",await p.status());throw e}
 }
 await check(a,'#bf-room[data-owner]')
 const code=await a.root.locator('aside input').inputValue()
 assert.equal(code.length,133)
 console.log('invitation created')
 await a.hit('party')
 await a.video.evaluate(v=>v.currentTime=12)
 await b.root.locator('aside input').fill(code);await b.hit('join')
 await check(b,'#bf-room[data-count="2"]');await check(a,'#bf-room[data-count="2"]')
 await b.page.waitForFunction(()=>[...document.querySelectorAll('video')].some(v=>v.paused&&Math.abs(v.currentTime-12)<0.1))
 console.log('PASS paused sync')
 assert.equal(await a.page.evaluate(()=>window.mics.length),0)
 await b.hit('power')
 await a.page.waitForFunction(()=>document.querySelector('#bf-room [data-key=power]').getAttribute('aria-pressed')==='false')
 await b.hit('power')
 await a.hit('far')
 await b.hit('near')
 await b.page.keyboard.press('ArrowLeft')
 await a.page.waitForFunction(()=>window.positions.some(([x,z])=>x>0.3 && z>0.2 && z<0.46))
 await b.page.waitForTimeout(1100)
 await a.hit('play')
 await b.page.waitForFunction(()=>[...document.querySelectorAll('video')].some(v=>!v.paused&&v.currentTime>12.2))
 await a.page.waitForTimeout(1700)
 const measure=async()=>Promise.all([a,b].map(p=>p.video.evaluate(v=>v.currentTime)))
 let times=await measure();console.log('running',times)
 // Exercise keyboard pause after the playback controls auto-hide. Starting
 // the synchronized session above exercises the touch path.
 await a.page.bringToFront()
 await a.root.locator('[data-key=play]:visible').first().press('Space')
 await b.page.waitForFunction(()=>[...document.querySelectorAll('video')].some(v=>v.paused&&v.currentTime>12.2))
 await a.page.waitForTimeout(1300)
 times=await measure();console.log('paused',times)
 assert(Math.abs(times[0]-times[1])<0.1)
 await a.page.bringToFront();await a.hit('mic')
 await b.page.waitForFunction(()=>window.samples>2048)
 console.log('PASS voice samples',await b.page.evaluate(()=>window.samples))
 await a.page.bringToFront();await a.hit('mic')
 assert(await a.page.evaluate(()=>window.mics.length===1 && window.mics.every(t=>t.readyState==='ended')))
 await b.page.bringToFront();await b.hit('mic')
 await a.page.waitForFunction(()=>window.samples>2048)
 await b.hit('party');await b.hit('leave')
 await check(a,'#bf-room[data-count="1"]')
 assert(await b.page.evaluate(()=>window.mics.length===1 && window.mics.every(t=>t.readyState==='ended')))
 await a.hit("party");await a.hit("leave")
 assert.deepEqual(errors,[])
 console.log("PASS movement, shared lighting, two-way voice, mic release, disconnect")
}finally{await browser.close()}
