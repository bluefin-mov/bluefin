// Exercise the browser-owned Connect form without starting pairing or contacting a peer.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
const engines = createRequire(import.meta.url)('playwright')
const origin = 'https://bluefin.mov'
const resources = {
  '/': ['text/html', '<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><link rel="stylesheet" href="/style.css"><div id="arrival" hidden><svg class="fin"></svg></div><canvas></canvas>'],
  '/style.css': ['text/css',readFileSync(new URL('../site/style.css',import.meta.url))],
  '/connect.js': ['text/javascript',readFileSync(new URL('../site/connect.js',import.meta.url))]
}
const browser = await engines[process.argv[2] || 'chromium'].launch()
try {
  const page = await browser.newPage({isMobile:true,hasTouch:true,colorScheme:'dark',reducedMotion:'reduce'})
  await page.route('**/*', route => {
    const url = new URL(route.request().url())
    const resource = url.origin === origin && resources[url.pathname]
    return resource ? route.fulfill({contentType:resource[0],body:resource[1]}) : route.abort()
  })
  await page.goto(origin)
  await page.evaluate(async () => {
    window.ui = await import('/connect.js')
    ui.installConnect(action => { if (action === 'close') ui.closeConnect() })
    window.update = data => ui.updateConnect(JSON.stringify({libraries:[],peers:0,...data}))
  })
  await page.evaluate(() => update({}))
  for (const colorScheme of ['light','dark']) {
    await page.emulateMedia({colorScheme})
    for (const opaque of [true,false]) {
      const palette = await page.evaluate(opaque => {
        document.body.toggleAttribute('data-opaque',opaque)
        const dialog = document.querySelector('#connect-dialog')
        const style = getComputedStyle(dialog)
        const backdrop = getComputedStyle(dialog,'::backdrop')
        return {
          tile:getComputedStyle(document.body).backgroundImage,
          paper:getComputedStyle(document.documentElement).backgroundColor,
          colors:[style.color,getComputedStyle(document.querySelector('#pair-show')).color],
          ink:getComputedStyle(document.documentElement).color,
          surface:style.backgroundColor,
          shade:backdrop.backgroundColor,
          filter:style.backdropFilter || style.webkitBackdropFilter
        }
      },opaque)
      assert(palette.tile.includes(colorScheme === 'dark' ? 'navy.png' : 'silver.png'))
      assert.equal(palette.paper,colorScheme === 'dark' ? 'rgb(7, 24, 40)' : 'rgb(193, 201, 208)')
      assert.deepEqual(palette.colors,[palette.ink,palette.ink])
      assert.equal(palette.surface,'rgba(0, 0, 0, 0)')
      assert.equal(palette.shade,'rgba(0, 0, 0, 0)')
      assert.equal(palette.filter,'none')
    }
  }
  // Safari can retain a keyboard-sized visual viewport after a canvas input.
  await page.evaluate(() => {
    const dialog = document.querySelector('#connect-dialog')
    dialog.style.setProperty('--pair-height','260px')
    dialog.style.setProperty('--pair-offset','40px')
  })
  const panelHeight = () => page.locator('#connect-dialog').evaluate(el => el.offsetHeight)
  assert(await panelHeight() > 300)
  await page.locator('#pair-entry').focus()
  assert(await panelHeight() <= 260)
  await page.locator('#pair-entry').blur()
  assert(await panelHeight() > 300)
  await page.tap('#pair-close')
  for (const [width,height] of [[320,480],[375,667],[390,720],[844,390],[932,430],[768,1024],[1366,768]]) {
    await page.setViewportSize({width,height})
    await page.evaluate(() => update({message:'Connection recovery will retry automatically.'}))
    const check = async () => {
      await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))))
      const result = await page.evaluate(() => {
        const box = document.querySelector('#connect-dialog')
        const rect = box.getBoundingClientRect()
        const body = document.querySelector('#pair-body')
        const close = document.querySelector('#pair-close').getBoundingClientRect()
        const paste = document.querySelector('#pair-paste')
        const expiry = document.querySelector('#pair-expiry')
        const view = window.visualViewport
        return [
          rect.top >= view.offsetTop - 1 && rect.bottom <= view.offsetTop + view.height + 1,
          rect.left >= -1 && rect.right <= view.width + 1,
          body.scrollWidth <= body.clientWidth + 1,
          !paste.offsetHeight || paste.offsetHeight <= 52,
          !expiry.offsetHeight || expiry.offsetHeight >= 44,
          close.top >= rect.top && close.bottom <= rect.bottom,
          body.clientHeight > 0 && getComputedStyle(document.querySelector('canvas')).visibility === 'hidden'
        ]
      })
      assert(result.every(Boolean), width+'×'+height+' '+JSON.stringify(result))
    }
    await check()
    await page.selectOption('#pair-expiry','custom')
    await page.fill('#pair-entry','ABCD-EFGH')
    await page.setViewportSize({width,height:Math.min(height,260)})
    await check()
    const box = await page.locator('#pair-body').boundingBox()
    const field = await page.locator('#pair-entry').boundingBox()
    assert(field.y >= box.y-1 && field.y + field.height <= box.y + box.height + 1)
    await page.setViewportSize({width,height})
    await page.evaluate(() => {
      document.activeElement.blur()
      update({libraries:Array.from({length:12}, (_,i) => 'Library '+i)})
      document.querySelector('#pair-body').scrollTop = 9999
    })
    await check()
    assert(await page.evaluate(() => {
      const body = document.querySelector('#pair-body')
      const before = body.scrollTop
      update({libraries:Array.from({length:12}, (_,i) => 'Library '+i)})
      return before > 0 && body.scrollTop === before &&
        body.getBoundingClientRect().bottom >= body.querySelector('#pair-libraries button:last-child').getBoundingClientRect().bottom
    }))
    await page.evaluate(() => update({received:true}))
    assert.equal(await page.locator('#pair-body').evaluate(el=>el.scrollTop),0)
    await page.tap('#pair-close')
    assert(await page.locator('canvas').isVisible())
    console.log(width+'×'+height+' Connect controls, keyboard space and scrolling passed')
  }
} finally { await browser.close() }
