// Real browser pointer capture, key auto-repeat, and editor isolation for
// both presentations. No decoders or accounts are required for this test.
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
const engine = process.argv[2] || 'chromium'
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
const read = name => readFileSync(new URL('../' + name,import.meta.url),'utf8')
const moduleURL = 'data:text/javascript;base64,'+Buffer.from(read('jump-controls.js')).toString('base64')
try {
  const page = await browser.newPage({hasTouch:true,viewport:{width:390,height:725}})
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  page.setDefaultTimeout(5000)
  for (const room of [false,true]) {
    const root = room ? '#bf-room' : '#bf-tv'
    const markup = read(room?'assets/room.html':'assets/television.html')
      .replace('<!--transport-->',read('assets/transport.html'))
    await page.setContent(`<!doctype html><style>${read('site/style.css')}${read('assets/media-dock.css')}
        ${root}{position:fixed!important;inset:0}</style>
        <div id="${root.slice(1)}" data-seekable data-ready ${room?'data-tv data-interior="0"':'data-flat'}>${markup}</div>`)
    await page.evaluate(async ({moduleURL,root})=>{
      const el=document.querySelector(root)
      const saved=window.saved??=new Map()
      window.seeks=[]
      el.addEventListener('click',e=>{
        const button=e.target.closest('[data-jump]')
        if(button)seeks.push(button.dataset.seconds)
      })
      el.addEventListener('change',()=>seeks.push('unintended slider change'))
      const {bindJumpControls}=await import(moduleURL)
      bindJumpControls(el,{getItem:key=>saved.get(key),setItem:(key,v)=>saved.set(key,v)})
    },{moduleURL,root})
    const row=page.locator('.transport')
    const play=row.locator('.primary')
    const back=row.locator('[data-jump=back]'), forward=row.locator('[data-jump=forward]')
    const input=page.getByRole('textbox',{name:'Seconds'})
    for(const [width,height] of [[320,568],[844,390],[1440,900],[390,725]]){
      await page.setViewportSize({width,height})
      await page.waitForTimeout(120)
      assert.equal(await row.locator('button:visible').count(),5)
      assert(await row.locator('[data-guide=next]').isDisabled())
      const [a,b]=await Promise.all([play.boundingBox(),row.boundingBox()])
      assert(Math.abs(a.x+a.width/2-b.x-b.width/2)<1,`Play off center at ${width}`)
    }
    assert.equal(await back.getAttribute('data-seconds'),room?'3':'10')
    assert.equal(await forward.getAttribute('data-seconds'),room?'240':'10')
    const box=await back.boundingBox()
    await page.mouse.move(box.x+box.width/2,box.y+box.height/2)
    await page.mouse.down()
    await input.waitFor()
    await page.mouse.up()
    assert.equal(await input.inputValue(),room?'3':'10')
    await input.fill('0')
    await page.getByRole('button',{name:'Save',exact:true}).tap()
    await input.waitFor()
    await input.fill('3')
    await input.press('Enter')
    await input.waitFor({state:'detached'})
    await forward.focus()
    await page.keyboard.down('Enter')
    await page.keyboard.down('Enter')
    await input.waitFor()
    await page.keyboard.up('Enter')
    await input.fill('240')
    await page.locator('.jump-editor [type=submit]').tap()
    assert.deepEqual(await page.evaluate(()=>seeks),[])
    await back.tap()
    await forward.tap()
    await forward.focus()
    await page.keyboard.press('Space')
    assert.deepEqual(await page.evaluate(()=>seeks),['3','240','240'])
    await back.focus()
    await page.keyboard.down('Space')
    await input.waitFor()
    await page.keyboard.up('Space')
    await input.fill('11')
    await input.press('Escape')
    assert.equal(await back.getAttribute('data-seconds'),'3')
    assert.deepEqual(await page.evaluate(()=>seeks),['3','240','240'])
    assert.deepEqual(errors,[])
    console.log(engine,root,'centered, held, saved, canceled and tapped')
  }
} finally { await browser.close() }
