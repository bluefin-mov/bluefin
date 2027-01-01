// Exercise the iPhone browser stylesheet with real room controls. Desktop
// Playwright engines do not expose Safari's floating bars or hardware notch.
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
const engine = process.argv[2] || 'chromium'
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
const read = name => readFileSync(new URL('../' + name, import.meta.url), 'utf8')
const simulateInsets = css => css.replace(/env\(safe-area-inset-(\w+)(?:,\s*0px)?\)/g, 'var(--$1)')
const site = read('site/style.css')
  .replace('(-webkit-touch-callout: none) and (height: 100lvh)', '(height: 100lvh)')
  .replace('(display-mode: browser) and (pointer: coarse)', '(display-mode: browser)')
const transport = read('assets/transport.html').replaceAll('data-action','data-key').replace('bf-playback','room-playback')
const room = read('assets/room.html').replace('<!--transport-->',transport)
try {
  const page = await browser.newPage({isMobile:true,hasTouch:true,reducedMotion:'reduce',colorScheme:'dark'})
  await page.setContent(`<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
    <style>${simulateInsets(site + read('assets/media-dock.css'))}
      :root {--left:0px;--right:0px;--top:52px;--bottom:34px}
      @media (orientation: landscape) { :root {--left:52px;--right:52px;--top:0px;--bottom:21px} }
    </style><body><canvas></canvas><video></video><textarea inputmode="none"></textarea>
    <div id="bf-room" data-tv data-seated data-ready data-seekable data-count="1">${simulateInsets(room)}</div>`)
  await page.addScriptTag({type:'module',content:read('site/release.js')+'\nkeepViewport()'})
  for (const [width,height] of [[390,694],[844,276],[844,390],[390,844],[390,694]]) {
    await page.setViewportSize({width,height})
    await page.waitForFunction(() => scrollY > 0)
    const result = await page.evaluate(() => {
      const room = document.querySelector('#bf-room')
      const canvas = room.querySelector('canvas')
      const {left,right,top,bottom} = canvas.getBoundingClientRect()
      // space/render.rs Layout::measure positions only the controls in the
      // current viewport. The canvas keeps its full extended dimensions.
      room.style.setProperty('--bf-controls', (-top) + 'px 0px ' + (bottom - innerHeight) + 'px 0px')
      const controls = [...room.querySelectorAll('.bar button,.seek input')].filter(b => b.offsetWidth)
      const pad = getComputedStyle(room)
      const outside = controls.filter(b => {
        const r = b.getBoundingClientRect()
        return r.left < parseFloat(pad.paddingLeft) || r.right > innerWidth-parseFloat(pad.paddingRight)
          || r.top < parseFloat(pad.paddingTop) || r.bottom > innerHeight-parseFloat(pad.paddingBottom)
          || !b.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))
      }).map(b => b.dataset.key || b.tagName)
      room.setAttribute('data-idle','')
      const hits = [[1,1],[innerWidth-1,innerHeight-1],[innerWidth/2,innerHeight/2]].every(([x,y]) =>
        document.elementFromPoint(x,y) === canvas)
      room.removeAttribute('data-idle')
      const root = getComputedStyle(document.documentElement)
      return {overflow:root.overflowY,background:root.backgroundColor,top:-top,bottom:bottom-innerHeight,
        left,right,outside,hits,count:controls.length,camera:getComputedStyle(canvas).touchAction,
        transport:pad.touchAction,behind:[...document.querySelectorAll('body > canvas,body > video,body > textarea')]
          .every(el => getComputedStyle(el).pointerEvents === 'none')}
    })
    const context = engine + ' ' + width + 'x' + height
    console.log(context, JSON.stringify(result))
    assert.equal(result.overflow, 'auto', context)
    assert.equal(result.background, 'rgb(7, 24, 40)', context)
    assert(result.top >= (width > height ? 115 : 52) && result.bottom >= 96, context)
    assert(result.left === 0 && result.right === width, context)
    assert(result.count > 6 && result.hits && result.behind, context)
    assert.equal(result.camera, 'none', context)
    assert.equal(result.transport, 'pan-y', context)
    assert.deepEqual(result.outside, [], context)
    const full = await page.evaluate(() => {
      const room = document.querySelector('#bf-room')
      room.setAttribute('data-full-video','')
      const rect = room.querySelector('.bar').getBoundingClientRect()
      const bounds = [rect.top, rect.left, rect.width, rect.height]
      room.removeAttribute('data-full-video')
      return bounds
    })
    assert.deepEqual(full, [0,0,width,height], context)
    const checkAnchor = async () => {
      await page.waitForFunction(() => {
        const rect=document.querySelector('body > canvas').getBoundingClientRect()
        const anchor=parseFloat(getComputedStyle(document.body,'::before').top)
        return Math.abs(rect.top+anchor)<=1 && rect.bottom >= innerHeight+anchor-1
      },null,{timeout:2500})
    }
    for (const key of ['data-edit','data-couch','data-theater','data-full-video','data-player-docked']) {
      for (const state of [true,false]) {
        await page.evaluate(([key,state])=>{
          const node=key==='data-player-docked'?document.body:document.querySelector('#bf-room')
          node.toggleAttribute(key,state)
          // Model a lost resting position during an orientation or view change.
          document.documentElement.style.scrollSnapType='none'
          scrollTo(0,0)
        },[key,state])
        await checkAnchor()
        await page.evaluate(()=>document.documentElement.style.removeProperty('scroll-snap-type'))
      }
    }
  }
  await page.evaluate(() => document.querySelector('#bf-room').remove())
  await page.waitForFunction(()=>scrollY >= 95 && getComputedStyle(document.documentElement).overflowY==='auto')
  assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector('body > canvas')).pointerEvents),'auto')
} finally { await browser.close() }
