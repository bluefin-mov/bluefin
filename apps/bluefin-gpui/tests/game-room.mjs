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
  await page.getByRole('button',{name:'F',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[4,128,0])
  // Simultaneous inputs share one bounded packet. There is no stale FIFO.
  await page.getByRole('button',{name:'1',exact:true}).tap()
  await page.getByRole('button',{name:'F',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[4,128,2])
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await page.getByRole('button',{name:'F',exact:true}).tap()
  await page.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')))
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await page.getByRole('button',{name:'Show direction pad'}).tap()
  await page.getByRole('button',{name:'Left',exact:true}).tap()
  await page.getByRole('button',{name:'Action',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>window.packet()),[4,0,48])
  await page.getByRole('button',{name:'Right',exact:true}).tap()
  await page.evaluate(()=>window.dispatchEvent(new Event('blur')))
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await page.evaluate(()=>{
    window.buttons=[]
    Object.defineProperty(navigator,'getGamepads',{value:()=>[{
      connected:true,mapping:'standard',axes:[0,0],
      buttons:Array.from({length:17},(_,i)=>({pressed:window.buttons.includes(i)}))
    }]})
  })
  const sample = buttons => page.evaluate(async buttons=>{
    window.buttons=buttons
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
  }, buttons)
  await sample([])
  await sample([0,1,9,15])
  assert.deepEqual(await page.evaluate(()=>window.packet()),[4,0,96])
  await sample([0,1,9,15])
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await sample([])
  await sample([14,15])
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  await sample([])
  await sample([14])
  await page.evaluate(()=>window.dispatchEvent(new Event('gamepaddisconnected')))
  await sample([14])
  assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
  for (const title of ['Reef Run','Prism Break','Current Runner','Star Catch','Beacon Sprint']) {
    await start()
    await page.evaluate(()=>window.peer([3,0,0,0]))
    assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
    await page.getByRole('button',{name:title,exact:true}).tap()
    await page.waitForFunction(()=>window.packet().length===257)
    const idle=await page.evaluate(()=>window.packet())
    assert.equal(idle[0],3)
    assert.equal(await page.locator('#keys button').count(),5)
    await page.evaluate(()=>window.peer([3,0,96,0]))
    await page.waitForFunction(idle=>window.packet().some((v,i)=>v!==idle[i]),idle)
    await page.evaluate(()=>window.peer([3,0,0,1]))
    await page.getByRole('button',{name:'Action',exact:true}).tap()
    assert.deepEqual(await page.evaluate(()=>window.packet()),[0])
    await page.tap('#leave')
    assert.equal(await page.locator('#keys button').count(),0)
  }
  await start()
  await page.evaluate(()=>window.peer([3,0,0,0]))
  // Original fixture waits for a key, then draws its hexadecimal digit.
  await page.setInputFiles('input',{name:'input.ch8',mimeType:'application/octet-stream',
    buffer:Buffer.from([0xf0,0x0a,0xf0,0x29,0xd1,0x25,0x12,0x06])})
  await page.waitForSelector('#keys.hex button')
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
  await page.waitForSelector('#keys.hex button')
  await page.waitForTimeout(60)
  // Reconnect clears the previous host's paused state.
  assert.equal((await page.evaluate(()=>window.packet())).length,257)
  assert.deepEqual(outside,[])
  assert.deepEqual(errors,[])
  console.log('Guest admission, answers, physical and virtual controls, all five arcade games, remote VM frames, pause and teardown passed.')
} finally {
  await browser.close()
}
