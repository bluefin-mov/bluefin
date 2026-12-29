// Started only by the opt-in live_cartridge test. The transient invitation
// goes through a private pipe, never argv, an HTTP request or the test log.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync, existsSync} from 'node:fs'
import {join, extname} from 'node:path'
const {chromium}=createRequire(import.meta.url)('playwright')
const site=process.env.BLUEFIN_TEST_SITE
const code=readFileSync(0,'utf8').trim()
if(!/^bfg1-[A-Za-z0-9_-]{128}$/.test(code))throw Error('No test invitation')
const origin='https://bluefin.mov'
const browser=await chromium.launch()
try {
 const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
 const problems=[]
 page.on('pageerror',()=>problems.push('guest exception'))
 await page.route('**/*',route=>{
   const u=new URL(route.request().url())
   const path=join(site,u.pathname)
   if(u.origin!==origin||u.hash||u.search||!existsSync(path)||route.request().method()!=='GET')return route.abort()
   const type={'.js':'text/javascript','.html':'text/html','.wasm':'application/wasm','.woff2':'font/woff2'}
   return route.fulfill({path,contentType:type[extname(path)]||'application/octet-stream'})
 })
 await page.goto(origin+'/play.html#'+code)
 await page.tap('#join')
 await page.getByRole('button',{name:'Choose a file'}).waitFor({timeout:35000})
 // A blank original 32 KiB Game Boy test cartridge. Tight JR loop.
 const rom=Buffer.alloc(32768);rom.set([0x18,0xfe],0x100)
 rom[0x147]=9;rom[0x149]=2
 let checksum=0;for(let i=0x134;i<=0x14c;i++)checksum=(checksum-rom[i]-1)&255
 rom[0x14d]=checksum
 const upload=page.locator('#keys input[type=file]')
 await upload.setInputFiles({name:'local-fixture.gb',mimeType:'application/octet-stream',buffer:rom})
 await page.getByRole('button',{name:'Send to screen'}).tap()
 await page.getByRole('heading',{name:'Player 1 controller'}).waitFor({timeout:15000})
 await page.keyboard.down('x')
 await page.waitForTimeout(650)
 await page.keyboard.up('x')
 await page.waitForTimeout(250)
 assert.deepEqual(problems,[])
 await page.tap('#leave')
} catch {
 // Do not allow any browser trace to include the address fragment.
 console.error('Unable to complete the live browser game room.')
 process.exitCode=1
} finally {await browser.close()}
