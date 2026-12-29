// Exercise the packaged game shelf with a disposable profile. All requests
// are intercepted locally, including original NES, Game Boy and Color fixtures.
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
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
// Original test cartridges draw a solid tile, then change its palette for A.
function handheld(color=false) {
  const rom=Buffer.alloc(32768),cpu=[],labels=new Map(),jumps=[]
  const emit=(...bytes)=>cpu.push(...bytes),label=name=>labels.set(name,cpu.length)
  const branch=(op,name)=>{emit(op,0);jumps.push([cpu.length-1,name])}
  // Increment a battery RAM boot counter before touching the display.
  emit(0x21,0,0xa0,0x34)
  emit(0xf3,0x31,0xfe,0xff,0xaf,0xe0,0x40,0x21,0,0x80,0x06,16,0x3e,0xff)
  label('tile');emit(0x22,0x05);branch(0x20,'tile');emit(0x3e,0x91,0xe0,0x40)
  label('loop');emit(0x3e,0x10,0xe0,0,0xf0,0,0xf0,0,0xe6,1);branch(0x28,'pressed')
  emit(0x3e,0xe4,0xe0,0x47,0x3e,0x86,0xe0,0x68,0x3e,0xe0,0xe0,0x69,0x3e,3,0xe0,0x69);branch(0x18,'loop')
  label('pressed');emit(0xaf,0xe0,0x47,0x3e,0x86,0xe0,0x68,0x3e,0xff,0xe0,0x69,0x3e,0x7f,0xe0,0x69);branch(0x18,'loop')
  for(const [at,name] of jumps){const offset=labels.get(name)-at-1;assert(offset>=-128&&offset<=127);cpu[at]=offset&255}
  rom.set([0xc3,0x50,1],0x100);rom.set(Buffer.from('BLUEFIN TEST'),0x134);rom[0x143]=color?0x80:0;rom[0x147]=9;rom[0x149]=2;rom.set(cpu,0x150)
  let sum=0;for(let i=0x134;i<=0x14c;i++)sum=(sum-rom[i]-1)&255;rom[0x14d]=sum
  return rom
}
const gb=handheld(),gbc=handheld(true)
const sourceOrigin='https://personal-games.example.org',sourceAddress=sourceOrigin+'/games.bluefin-games'
const gameManifest={version:1,games:[{title:'Source Game Boy',url:'original.gb',sha256:createHash('sha256').update(gb).digest('hex')},{title:'Source Color',url:'original.gbc',sha256:createHash('sha256').update(gbc).digest('hex')}]}
const sourceReads=[]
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
    if(url.origin===sourceOrigin){
      assert.equal(r.method(),'GET');assert.equal(r.headers().authorization,undefined);assert.equal(r.headers().cookie,undefined);assert.equal(r.headers().referer,undefined)
      sourceReads.push(url.pathname)
      const body=url.pathname==='/games.bluefin-games'?Buffer.from(JSON.stringify(gameManifest)):url.pathname==='/original.gb'?gb:url.pathname==='/original.gbc'?gbc:null
      if(!body)return route.abort()
      return route.fulfill({body,headers:{'Access-Control-Allow-Origin':origin,'Cache-Control':'no-store'},contentType:url.pathname.endsWith('.bluefin-games')?'application/json':'application/octet-stream'})
    }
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
  // Reach the visible editing actions with the same directions a TV remote uses.
  await key('ArrowDown',10)
  await key('ArrowLeft')
  await key('Enter')
  assert.notEqual((await save())[3],draft,'Undo did not change the painted maze')
  await snap('maker-undo')
  await key('ArrowRight')
  await key('Enter')
  assert.equal((await save())[3],draft,'Redo did not recover the painted maze')
  await snap('maker-redo')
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
    await page.waitForTimeout(1600)
    await game()
  }
  await upload('bluefin-level',Buffer.from(JSON.stringify({...JSON.parse(draft),title:'Private puzzle'})))
  await snap('imported')
  await exit()
  await key('ArrowRight',2)
  await snap('systems')
  // All choices stay on this page, with a playable first row and Back to the system list.
  const documents = ctx.pages().length
  const location = page.url()
  for (const system of ['nes','gb','gbc','chip','super','sms','gg','sg','pce']) {
    await key('Enter')
    await snap('system-'+system)
    await game()
    await page.waitForTimeout(420)
    await snap('play-'+system)
    await exit()
    await key('ArrowLeft')
    assert.equal(ctx.pages().length,documents)
    assert.equal(page.url(),location)
    if(system!=='pce')await key('ArrowDown')
  }
  await key('ArrowUp',8)
  await key('Enter')
  await key('ArrowDown')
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
  // The post-boot tile map can retain different tiles in the middle.
  // Sample the cartridge-controlled corner of the actual console instead.
  const pixel=async png=>page.evaluate(async data=>{
    const bitmap=await createImageBitmap(new Blob([Uint8Array.from(data)],{type:'image/png'}))
    const ctx=document.createElement('canvas').getContext('2d')
    ctx.drawImage(bitmap,-60,-330)
    bitmap.close()
    return [...ctx.getImageData(0,0,1,1).data].slice(0,3)
  },[...png])
  const frame=async(name,held=false)=>{
    for(let attempt=0;attempt<5;attempt++){
      const png=await page.screenshot(), color=await pixel(png)
      // Capturing a software-rendered frame can itself trigger the automatic
      // pause after 750 ms. Resume only on the pause panel's navy background.
      if(color[2]>color[0] && color[1]<65 && color[2]<90){
        await key('Enter')
        if(held)await page.keyboard.down('x')
        await page.waitForTimeout(500)
        continue
      }
      if(process.env.BLUEFIN_QA_CAPTURE)(await import('node:fs')).writeFileSync(join(process.env.BLUEFIN_QA_CAPTURE,name+'.png'),png)
      return color
    }
    assert.fail('The console remained paused while checking '+name)
  }
  const rgb=await frame('homebrew')
  assert(rgb[2]>160 && rgb[2]>rgb[0]+70,'NES cartridge did not draw blue: '+rgb)
  await key('Enter')
  await exit()
  for(const [kind,rom] of [['gb',gb],['gbc',gbc]]){
    await key('ArrowRight',7)
    await upload(kind,rom)
    await page.waitForTimeout(600)
    const idle=await frame('homebrew-'+kind)
    await page.keyboard.down('x');await page.waitForTimeout(400)
    const pressed=await frame('homebrew-'+kind+'-button',true)
    await page.keyboard.up('x');await page.waitForTimeout(400)
    const released=await frame('homebrew-'+kind+'-released')
    assert.notDeepEqual(pressed,idle,kind+' did not render A input')
    assert.deepEqual(released,idle,kind+' did not release A input')
    await key('Enter')
    await exit()
  }
  await key('ArrowRight',7)
  const ramKey=createHash('sha256').update('gb').update(Buffer.of(0)).update(gb).digest('hex')
  const revisions=()=>page.evaluate(key=>JSON.parse(bluefinPreferences.getItem('bluefin.gpui.battery.v1')||'{}').entries?.[key],ramKey)
  const original=(await revisions())?.current
  assert.equal(original?.data?.length,16384,'missing 8 KiB Game Boy battery')
  await snap('personal-consoles')
  const personalCount=()=>page.screenshot({clip:{x:20,y:175,width:320,height:24}})
  const countBefore=await personalCount()
  await key('ArrowDown',2)
  const dialogs=[]
  const approve=async dialog=>{
    dialogs.push([dialog.type(),dialog.message()])
    if(dialog.type()==='prompt')await dialog.accept(sourceAddress)
    else await dialog.accept()
  }
  page.on('dialog',approve)
  await key('Enter')
  await page.waitForTimeout(1800)
  assert.equal(sourceReads.length,3)
  assert.deepEqual(dialogs.map(d=>d[0]),['prompt','confirm'])
  assert(dialogs[1][1].includes(new URL(sourceAddress).host))
  await snap('source-deduplicated')
  // Reset the category to its first row, exposing the unchanged personal count.
  await key('ArrowRight',7)
  assert.deepEqual(await personalCount(),countBefore,'Source duplicated an existing cartridge')
  // My games is Files, Folder, Source, Remember, Maker before saving a link.
  await key('ArrowDown',3)
  await key('Enter')
  await page.waitForFunction(address=>JSON.parse(bluefinPreferences.getItem('bluefin.gpui.puzzles.v1')||'[]')[5]?.includes(address),sourceAddress)
  await snap('source-remembered')
  // The saved source replaces Remember with Refresh, followed by Forget.
  await key('ArrowRight',7)
  await key('ArrowDown',3)
  await key('Enter')
  await page.waitForTimeout(1800)
  assert.equal(sourceReads.length,6)
  assert.equal(dialogs.filter(d=>d[0]==='confirm').length,2)
  await snap('source-refreshed')
  await key('ArrowRight',7)
  assert.deepEqual(await personalCount(),countBefore,'Refresh duplicated an existing cartridge')
  await key('ArrowDown',5)
  await key('Enter')
  await page.waitForFunction(()=>JSON.parse(bluefinPreferences.getItem('bluefin.gpui.puzzles.v1')||'[]')[5]?.[0]?.automatic===true)
  await page.waitForTimeout(1500)
  assert.equal(sourceReads.length,7, 'unchanged source should only transfer its manifest')
  assert.equal(dialogs.filter(d=>d[0]==='confirm').length,3)
  await snap('source-auto')
  // A new document must re-fetch games even if its saved source address is unchanged.
  await page.goto('about:blank')
  await open()
  await page.waitForTimeout(1600)
  assert.equal(sourceReads.length,10)
  assert.equal(dialogs.filter(d=>d[0]==='confirm').length,3)
  await key('ArrowRight',4)
  await key('ArrowDown',4)
  await key('Enter')
  await page.waitForFunction(()=>JSON.parse(bluefinPreferences.getItem('bluefin.gpui.puzzles.v1')||'[]')[5]?.length===0)
  await snap('source-forgotten')
  page.off('dialog',approve)
  // Load the same bytes under a fresh document. The boot counter must
  // increment from the previously saved value, not from the power-on value.
  await page.goto('about:blank')
  await open()
  assert.deepEqual((await revisions()).current,original)
  await key('ArrowRight',4)
  await upload('gb',gb)
  await page.waitForTimeout(650)
  await exit()
  const entries=await revisions()
  assert.deepEqual(entries.previous,original)
  assert.equal(entries.current.sequence,original.sequence+1)
  assert.equal(parseInt(entries.current.data.slice(0,2),16),(parseInt(original.data.slice(0,2),16)+1)&255)
  assert(!JSON.stringify(await ctx.storageState()).includes('private-fixture'))
  assert.deepEqual(unexpected,[])
  assert.deepEqual(errors,[])
  console.log('Boards, Maker recovery, NES, GB and GBC rendered input, battery restoration, source dedup, explicit remember, refresh and forget passed')
}finally{await browser.close()}
