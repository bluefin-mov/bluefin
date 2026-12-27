// Exercise the packaged game shelf with a disposable profile. All requests
// are intercepted locally, including the two homebrew cartridge fixtures.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {existsSync,readFileSync} from 'node:fs'
import {extname,join,resolve} from 'node:path'
const {chromium}=createRequire(import.meta.url)('playwright')
const root=resolve(process.argv[2]),origin='https://bluefin.mov'
const headers={}
for(const line of readFileSync(join(root,'_headers'),'utf8').split('\n').slice(1)){
  if(!line.startsWith('  '))break
  const i=line.indexOf(':')
  headers[line.slice(2,i)]=line.slice(i+1).trim()
}
const mime={'.woff2':'font/woff2','.webmanifest':'application/manifest+json','.svg':'image/svg+xml','.js':'text/javascript','.html':'text/html','.css':'text/css','.png':'image/png','.json':'application/json'}
const browser=await chromium.launch({args:['--enable-unsafe-swiftshader','--use-angle=swiftshader','--enable-webgl']})
try{
  const ctx=await browser.newContext({viewport:{width:390,height:844},hasTouch:true,isMobile:true,serviceWorkers:'block'})
  const page=await ctx.newPage()
  const errors=[],unexpected=[]
  page.setDefaultTimeout(60000)
  page.on('pageerror',e=>{errors.push(e.message); console.error(e.message)})
  await ctx.route('**/*',route=>{
    const r=route.request(),url=new URL(r.url())
    if(r.method()!=='GET'||r.postData()||r.url().includes('private-fixture'))unexpected.push(url.pathname)
    const path=join(root,url.pathname==='/'?'index.html':url.pathname.slice(1))
    if(url.origin!==origin||r.method()!=='GET'||!existsSync(path))return route.abort()
    return route.fulfill({path,headers,contentType:mime[extname(path)]||'application/octet-stream'})
  })
  const cdp=await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{protocol:'ctap2',ctap2Version:'ctap2_1',transport:'internal',hasResidentKey:true,hasUserVerification:true,isUserVerified:true,automaticPresenceSimulation:true,hasPrf:true,hasHmacSecret:true}})
  const open=async()=>{
    await page.goto(origin+'/#games')
    await page.locator('#unlock').click()
    await page.waitForFunction(()=>!document.querySelector('#gate')||!document.querySelector('#unlock').disabled)
    if((await page.locator('#hint').textContent({timeout:200}).catch(()=>''))?.includes('finish setup'))await page.locator('#unlock').click()
    await page.locator('body > canvas').first().waitFor({state:'visible'})
    await page.waitForTimeout(1250)
  }
  const key=async(k,count=1)=>{while(count--){await page.keyboard.press(k);await page.waitForTimeout(180)}}
  const active=async value=>page.waitForFunction(v=>window.bluefinPlayingGame===v,value)
  const snap=async name=>{
    await page.waitForTimeout(300)
    if(process.env.BLUEFIN_QA_CAPTURE)await page.screenshot({path:join(process.env.BLUEFIN_QA_CAPTURE,name+'.png')})
    assert.deepEqual(errors,[])
  }
  const game=async()=>{await key('Enter');await active(true)}
  const exit=async()=>{await key('Escape',2);await active(false)}
  const save=()=>page.evaluate(()=>JSON.parse(bluefinPreferences.getItem('bluefin.gpui.puzzles.v1')||'[]'))
  await open()
  await snap('shelf')
  await key('ArrowDown',5)
  for(const name of ['lights','four','sweep','cargo']){
    await game()
    await key('Enter')
    await snap(name)
    await key('Escape')
    await key('ArrowDown',2)
    await key('Enter')
    await snap(name+'-help')
    await key('Enter')
    await exit()
    await key('ArrowDown')
  }
  await game()
  await key('ArrowRight',2)
  await key('Enter',2)
  const draft=(await save())[3]
  assert.equal(JSON.parse(draft).kind,'bluefin-maze')
  await snap('maker')
  await key('Escape')
  await key('ArrowDown',3)
  await key('Enter')
  assert.deepEqual((await save())[4],[draft])
  await snap('saved')
  await key('Escape')
  await active(false)
  // Navigating to the same fragment alone keeps the current document alive.
  await page.goto('about:blank')
  await open()
  assert.equal((await save())[3],draft)
  assert.deepEqual((await save())[4],[draft])
  await key('ArrowRight',4)
  const upload=async(name,buffer)=>{
    const picker=page.waitForEvent('filechooser')
    await key('Enter')
    await (await picker).setFiles({name:'private-fixture.'+name,mimeType:'application/octet-stream',buffer})
    await page.waitForTimeout(650)
    await game()
  }
  await upload('bluefin-level',Buffer.from(JSON.stringify({...JSON.parse(draft),title:'Private puzzle'})))
  await snap('imported')
  await exit()
  await key('ArrowRight',2)
  await snap('systems')
  // Original iNES cartridge. Wait for the PPU, then set a blue backdrop.
  const data=Buffer.alloc(16+16384+8192)
  data.set([0x4e,0x45,0x53,26,1,1])
  data.set([
    0x2c,2,0x20,0x10,0xfb,0x2c,2,0x20,0x10,0xfb,
    0xa9,0x3f,0x8d,6,0x20,0xa9,0,0x8d,6,0x20,0xa9,0x21,0x8d,7,0x20,
    0xa9,0,0x8d,6,0x20,0x8d,6,0x20,0x4c,0x21,0x80
  ],16)
  data.set([0,128],16+16384-4)
  await upload('nes',data)
  await snap('homebrew')
  // Check the cartridge output, not just the host controls around it.
  const pixel=await page.screenshot({clip:{x:195,y:422,width:1,height:1}})
  const rgb=await page.evaluate(async png=>{
    const bitmap=await createImageBitmap(new Blob([Uint8Array.from(png)],{type:'image/png'}))
    const ctx=document.createElement('canvas').getContext('2d')
    ctx.drawImage(bitmap,0,0)
    return [...ctx.getImageData(0,0,1,1).data].slice(0,3)
  },[...pixel])
  assert(rgb[2]>160 && rgb[2]>rgb[0]+70,'NES cartridge failed to draw its blue backdrop: '+rgb)
  await exit()
  assert(!JSON.stringify(await ctx.storageState()).includes('private-fixture'))
  assert.deepEqual(unexpected,[])
  assert.deepEqual(errors,[])
  console.log('Four playable boards, guides, draft and library recovery, private maze and NES program passed')
}finally{await browser.close()}
