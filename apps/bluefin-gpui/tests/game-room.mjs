// Run against a staged static release. Serve it only through Playwright's
// local route. The real WASM runs, with a deterministic peer instead of DNS.
import { strict as assert } from 'node:assert'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
const site = process.argv[2]
const browser = await chromium.launch()
try {
  const page = await browser.newPage({ viewport:{width:390,height:844},hasTouch:true })
  const outside = [], errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.route('**/*', route => {
    const url = new URL(route.request().url())
    if (url.origin !== 'https://bluefin.mov' || url.search || url.hash) {
      outside.push(url.origin)
      return route.abort()
    }
    const file = join(site,url.pathname)
    if (file.endsWith('/bluefin_gpui.js')) {
      let script = readFileSync(file,'utf8')
      assert(script.includes('export function playGuest('))
      script = script.replace('export function playGuest(', 'function dialGuest(')
      assert(script.includes('export function wakeGameGuest('))
      script = script.replace('export function wakeGameGuest(', 'function signalGuest(')
      // Preserve all imports, the module initializer and the actual VM.
      script += `
      export function wakeGameGuest() { window.wakes = (window.wakes || 0) + 1 }
      export async function playGuest(code, send, receive) {
        if (!/^bfg1-/.test(code)) throw Error()
        window.vmSteps = 0
        const step = PocketGame.prototype.step
        PocketGame.prototype.step = function (...args) {
          window.vmSteps++
          return step.apply(this,args)
        }
        window.packet = () => [...send()]
        window.peer = frame => receive(new Uint8Array(frame))
        await new Promise(resolve => { window.hangup = resolve })
      }`
      return route.fulfill({ body:script,contentType:'text/javascript' })
    }
    return route.fulfill({path:file})
  })
  await page.goto('https://bluefin.mov/play.html#invalid')
  await page.waitForSelector('#join[hidden]',{state:'attached'})
  assert.equal(await page.evaluate(()=>location.hash),'')
  async function start() {
    await page.goto('about:blank')
    await page.goto('https://bluefin.mov/play.html#bfg1-'+'A'.repeat(128))
    assert.equal(await page.evaluate(()=>location.hash),'')
    assert.equal(await page.locator('canvas').count(),1)
    await page.tap('#join')
    await page.waitForFunction(()=>!!window.peer)
  }
  await start()
  await page.evaluate(()=>window.peer([1,2,4,0,0,1]))
  await page.getByRole('button',{name:'B',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[1,4,2])
  assert((await page.evaluate(()=>window.wakes)) > 0,'Input must wake the transport')
  await page.evaluate(()=>window.peer([1,2,4,2,2,2]))
  assert.match(await page.textContent('h1'),/Player B · 2 points/)
  assert.equal(await page.locator('#keys button:disabled').count(),4)
  await page.tap('#leave')
  assert.equal(await page.locator('#keys button').count(),0)
  await start()
  await page.evaluate(()=>window.peer([2,...new Array(256).fill(255)]))
  assert.equal(await page.locator('#keys button').count(),16)
  assert.deepEqual(await page.evaluate(()=>window.packet()),[4,0,0])
  await page.getByRole('button',{name:'F',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[4,128,0])
  // Simultaneous inputs share one bounded packet. There is no stale FIFO.
  await page.getByRole('button',{name:'1',exact:true}).tap()
  await page.getByRole('button',{name:'F',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[4,128,2])
  await page.evaluate(()=>window.peer([2,...new Array(256).fill(0),2,215]))
  await page.getByRole('button',{name:'F',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[14,2,215,128,0])
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await page.getByRole('button',{name:'F',exact:true}).tap()
  await page.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')))
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await start()
  await page.evaluate(()=>window.peer([3,0,0,0]))
  // Original fixture waits for a key, then draws its hexadecimal digit.
  await page.setInputFiles('input',{name:'input.ch8',mimeType:'application/octet-stream',
    buffer:Buffer.from([0xf0,0x0a,0xf0,0x29,0xd1,0x25,0x12,0x06])})
  await page.waitForSelector('#keys button')
  await page.evaluate(()=>window.peer([3,0,8,0]))
  await page.waitForTimeout(100)
  assert((await page.evaluate(()=>window.vmSteps)) > 1,
    'VM execution must advance even when no network send callback runs')
  const frame=await page.evaluate(()=>window.packet())
  assert.equal(frame.length,257)
  assert.deepEqual(frame.slice(0,3),[3,0xf0,0])
  const wakeCount = await page.evaluate(()=>window.wakes)
  await page.waitForTimeout(60)
  assert.equal(await page.evaluate(()=>window.wakes),wakeCount,'Unchanged frames must not wake the network')
  await page.evaluate(()=>window.peer([3,0,0,1]))
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await page.evaluate(()=>window.hangup())
  await page.waitForSelector('#join')
  await page.tap('#join')
  await page.waitForFunction(()=>!!window.peer)
  await page.evaluate(()=>window.peer([3,0,0,0]))
  await page.setInputFiles('input',{name:'again.ch8',mimeType:'application/octet-stream',
    buffer:Buffer.from([0x60,3,0xf0,0x29,0xd1,0x25,0x12,0x06])})
  await page.waitForSelector('#keys button')
  await page.waitForTimeout(60)
  // Reconnect clears the previous host's paused state.
  assert.equal((await page.evaluate(()=>window.packet())).length,257)
  const begin=async(name,data,prior=false)=>{
    await start()
    await page.evaluate(()=>window.peer([9,0]))
    await page.locator('#keys input[type=file]').setInputFiles({name,mimeType:'application/octet-stream',buffer:data})
    if(name.endsWith('.gb')){
      await page.getByText('Keep saves on this phone',{exact:false}).click()
      if(prior)await page.getByText('Start from previous revision').click()
    }
    await page.getByRole('button',{name:'Send to screen'}).click()
    await page.waitForFunction(()=>{const b=window.packet();if(b[0]===0)return false;window.first=b;return true})
    return page.evaluate(()=>window.first)
  }
  const sample=Buffer.from([0x60,3,0xf0,0x29,0xd1,0x25,0x12,0x06])
  for(const worker of [2,3]){
    assert.deepEqual(await begin('user.ch8',sample),[11])
    await page.evaluate(()=>window.peer([11]))
    assert.deepEqual(await page.evaluate(()=>window.packet()),[11])
    assert.deepEqual((await page.evaluate(()=>window.packet())).slice(0,6),[9,6,0,0,0,8])
    assert.deepEqual(await page.evaluate(()=>window.packet()),[10,...sample])
    await page.evaluate(worker=>{window.peer([9,1]);window.peer(worker===2?[2,...Array(256).fill(3)]:[3,0,0,0])},worker)
    await page.waitForSelector('#keys button')
    if(worker===3)await page.waitForFunction(()=>window.packet().length===257)
    else assert.equal(await page.locator('canvas').isVisible(),true)
    await page.tap('#leave')
  }
  const rom=Buffer.alloc(32768)
  async function enter(previous,expected){
    const header=await begin('test.gb',rom,previous)
    assert.deepEqual(header,[9,1,0,0,128,0,0,0,0,expected.length])
    const tail=await page.evaluate(()=>{
      const bytes=[]
      for(let i=0;i<20;i++){const b=window.packet();if(b[0]!==10)break;bytes.push(...b.slice(1))}
      window.peer([9,1]);window.peer([7,0,0,0])
      return bytes.slice(32768)
    })
    assert.deepEqual(tail,expected)
  }
  async function checkpoint(n,rev,bytes){
    await page.evaluate(([n,bytes])=>{
      window.peer([12,0,0,0,n,0,bytes[0]])
      window.peer([12,0,0,0,n,1,...bytes.slice(1)])
    },[n,bytes])
    await page.getByText('Saved to this phone · revision '+rev).waitFor()
    assert.deepEqual(await page.evaluate(()=>window.packet()),[13,0,0,0,n,1])
  }
  await enter(false,[])
  await checkpoint(1,1,[1,2,3])
  await checkpoint(2,2,[4,5,6])
  await page.tap('#leave')
  await enter(false,[4,5,6])
  await page.tap('#leave')
  await enter(true,[1,2,3])
  // Another tab moved the head. Updating this stale revision must fail.
  await page.evaluate(()=>new Promise((resolve,reject)=>{
    const request=indexedDB.open('bluefin-pocket-saves')
    request.onsuccess=()=>{
      const db=request.result,tx=db.transaction('revisions','readwrite')
      const c=tx.objectStore('revisions').openCursor()
      c.onsuccess=()=>c.result.update({...c.result.value,revision:3})
      tx.oncomplete=()=>{db.close();resolve()};tx.onabort=reject
    }
  }))
  await page.evaluate(()=>window.peer([12,0,0,0,1,1,99]))
  await page.getByText('Could not save.',{exact:false}).waitFor()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[13,0,0,0,1,0])
  await page.tap('#leave')
  await enter(false,[4,5,6])
  assert.deepEqual(errors,[])
  console.log('Adaptive CHIP-8 routing, phone save, recovery and stale-writer rejection passed.')
  assert.deepEqual(outside,[])
  assert.deepEqual(errors,[])
  console.log('Guest admission, answers, keypad, remote VM frames, pause and teardown passed.')
} finally {
  await browser.close()
}
