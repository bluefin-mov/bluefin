import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
const {chromium}=createRequire(import.meta.url)('playwright')
const browser=await chromium.launch()
try {
  const page=await browser.newPage({viewport:{width:390,height:844},hasTouch:true})
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.route('**/*',route=>{
    const u=new URL(route.request().url())
    assert.equal(u.origin,'https://bluefin.mov')
    if(u.pathname==='/play.html')return route.fulfill({body:readFileSync('site/play.html','utf8').replace('/assets/BUILD_ID/play.js','/play.js'),contentType:'text/html'})
    if(u.pathname==='/play.js')return route.fulfill({body:readFileSync('site/play.js','utf8').replace("integrity:'MODULE_DIGEST',",''),contentType:'text/javascript'})
    if(u.pathname==='/bluefin_gpui.js')return route.fulfill({body:`export default async()=>{};export function wakeGameGuest(){window.woken=true};export async function playGuest(code,send,receive){window.packet=()=>[...send()];window.peer=p=>receive(new Uint8Array(p));await new Promise(r=>window.hangup=r)}`,contentType:'text/javascript'})
    if(u.pathname==='/bluefin.wasm.bin')return route.fulfill({body:Buffer.from('1f8b080000000000000303000000000000000000','hex')})
    return route.fulfill({status:404,body:''})
  })
  await page.goto('https://bluefin.mov/play.html#bfg1-'+'A'.repeat(128))
  assert.equal(await page.evaluate(()=>location.hash),'')
  await page.locator('#join').tap()
  await page.waitForFunction(()=>!!window.peer)
  const state={epoch:1,phase:0,kind:0,round:0,prompt:'Caption Current',options:[],seat:0,score:0,submitted:false,vote:0,paused:false,own:null}
  async function party(overrides){Object.assign(state,overrides);await page.evaluate(p=>peer([5,...new TextEncoder().encode(JSON.stringify(p))]),state)}
  const packet=()=>page.evaluate(()=>JSON.parse(new TextDecoder().decode(new Uint8Array(window.packet().slice(1)))))
  await party({})
  assert.match(await page.locator('#status').textContent(),/You joined/)
  await party({epoch:2,phase:1,round:1,prompt:'A name for a submarine'})
  await page.locator('#caption').fill('<img src=x onerror=alert(1)>')
  await page.locator('#caption-submit').tap()
  assert.deepEqual(await packet(),{epoch:2,text:'<img src=x onerror=alert(1)>'})
  await party({submitted:true})
  assert.match(await page.locator('#status').textContent(),/Caption received/)
  await party({epoch:3,phase:2,options:['<img src=x onerror=alert(1)>','Friendly fish'],own:1})
  assert.equal(await page.locator('#caption-form').isVisible(),false)
  assert.equal(await page.locator('#keys img').count(),0)
  assert.equal(await page.locator('#keys button').first().isDisabled(),true)
  await page.locator('#keys button').nth(1).tap()
  assert.deepEqual(await packet(),{epoch:3,vote:2})
  await party({vote:2,paused:true})
  assert.equal(await page.locator('#keys button:disabled').count(),2)
  await party({epoch:4,phase:3,paused:false})
  assert.equal(await page.locator('#keys button').count(),0)
  const board=[6,0,1,1,0,0,64,1,...'.'.repeat(64).split('').map(c=>c.charCodeAt(0))]
  board[8+12]='p'.charCodeAt(0)
  await page.evaluate(p=>peer(p),board)
  assert.equal(await page.locator('#board button').count(),64)
  const e7=page.getByRole('button',{name:'e7 Black Pawn',exact:true})
  await e7.tap()
  assert.deepEqual(await page.evaluate(()=>packet()),[6,0,1,12])
  board[2]=2;board[6]=12
  await page.evaluate(p=>peer(p),board)
  assert.equal(await e7.getAttribute('aria-pressed'),'true')
  board[5]=1
  await page.evaluate(p=>peer(p),board)
  await page.getByRole('button',{name:'Knight',exact:true}).tap()
  assert.deepEqual(await page.evaluate(()=>packet()),[6,0,2,67])
  board[4]=1;board[3]=0
  await page.evaluate(p=>peer(p),board)
  assert.equal(await page.locator('#board button:disabled').count(),64)
  await page.locator('#leave').tap()
  assert.equal(await page.locator('#board').isVisible(),false)
  assert.equal(await page.locator('#caption-form').isVisible(),false)
  assert.deepEqual(errors,[])
  console.log('Party captions, safe text, votes, pause, rotated board, promotion and exit passed.')
} finally {await browser.close()}
