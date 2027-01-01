// Exercise the production room and flat-player DOM, including the optional
// title artwork, long episode names and timed skip action on a small screen.
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
const {chromium, webkit} = createRequire(import.meta.url)('playwright')
const engine = process.argv[2] || 'chromium'
const browser = await ({chromium, webkit})[engine].launch()
const read = name => readFileSync(new URL('../' + name, import.meta.url), 'utf8')
const css = read('site/style.css') + read('assets/media-dock.css')
const viewports = [[390, 725], [320, 568], [430, 932], [520, 320], [568, 320], [640, 360], [651, 360], [667, 320], [844, 390], [1440, 900]]
try {
  for (const room of [true, false]) {
    const page = await browser.newPage({reducedMotion:'reduce'})
    const id = room ? 'bf-room' : 'bf-tv'
    let transport = read('assets/transport.html')
    if (room) transport = transport.replaceAll('data-action', 'data-key')
      .replace('bf-playback', 'room-playback').replaceAll('data-key="guide:', 'data-action="guide:')
    const markup = read(room ? 'assets/room.html' : 'assets/television.html').replace('<!--transport-->', transport)
    await page.setContent(`<!doctype html><style>${css}
      body {margin:0;background:linear-gradient(135deg,#97785a,#131114 56%,#584032)}
      #${id} {position:fixed!important;inset:0}
    </style><div id="${id}" data-ready data-seekable data-glass ${room ? 'data-tv data-offset data-count="1"' : 'data-flat'}>${markup}</div>`)
    await page.evaluate(() => {
      const q = s => document.querySelector(s)
      q('.notice').hidden = true
      const logo = q('.title-logo')
      const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="500" height="160"><text x="0" y="120" font-size="130" font-family="sans-serif" font-weight="bold" fill="white">ORBIT</text></svg>'
      logo.src = 'data:image/svg+xml,' + encodeURIComponent(svg)
      logo.hidden = false
      q('.media-title').hidden = true
      q('.media-subtitle').hidden = false
      q('.media-subtitle').textContent = 'S2:E8 · A very long episode title taking more than one line on a phone'
      q('.ends-at').textContent = 'Ends at 8:23 PM'
      q('.seek').hidden = false
      q('.elapsed').textContent = '1:25:33'
      q('.remaining').textContent = '−1:26:08'
      q('.seek input').value = 500
      for (const btn of document.querySelectorAll('[data-guide]')) btn.hidden = false
      for (const key of ['tracks','cc','more-local']) q(`[data-key="${key}"],[data-action="${key}"]`).hidden = true
      const actions = document.createElement('div')
      actions.className = 'row guide-actions'
      actions.innerHTML = '<button data-action="guide:skip">Skip intro</button>'
      q('.deck').append(actions)
      return logo.decode()
    })
    for (const retired of [false, true]) {
      if (retired) await page.evaluate(id => {
        document.getElementById(id).setAttribute('data-retired','')
        document.querySelector('.guide-actions').innerHTML =
          '<button data-action="guide:replay">Replay</button><button data-action="guide:next">Next episode</button>'
        for (const key of ['audio','subtitles']) document.querySelector('[data-guide='+key+']').hidden = true
      }, id)
      await checkLayout(retired)
    }
    // Capture the layer that WebKit would hand off after exiting fullscreen.
    // A poster supplies intrinsic video dimensions without a codec dependency.
    for (const [w,h] of [[640,360],[640,480],[360,640]]) {
      await page.evaluate(([w,h]) => {
        const canvas = document.createElement('canvas')
        canvas.width = w
        canvas.height = h
        const decoder = document.createElement('video')
        decoder.poster = canvas.toDataURL()
        decoder.style.cssText = 'position:absolute;width:1024px;height:1024px;opacity:0;transform:scale(0);clip-path:circle(10%)'
        decoder.setAttribute('data-room-plane','')
        decoder.dataset.nativePlayer = 'pip'
        document.body.append(decoder)
      },[w,h])
      for (const [width,height] of [[390,844],[844,390]]) {
        await page.setViewportSize({width,height})
        await page.waitForFunction(([w,h]) => {
          const v = document.querySelector('video[data-native-player=pip]')
          const box = v.getBoundingClientRect()
          const style = getComputedStyle(v)
          return box.width > 0 && box.height > 0 &&
            box.width <= innerWidth + 1 && box.height <= innerHeight + 1 &&
            Math.abs(box.width/box.height-w/h)<.01 && style.pointerEvents==='none' &&
            style.opacity==='1' && style.visibility==='visible' &&
            style.transform==='none' && style.clipPath==='none'
        }, [w,h], {timeout:3000})
      }
      await page.evaluate(() => document.querySelector('video[data-native-player=pip]').remove())
    }
    async function checkLayout(retired) {
      for (const [width,height] of viewports) {
        await page.setViewportSize({width,height})
        const context = `${engine} ${id} ${retired ? "finished" : "playing"} ${width}×${height}`
        if (!retired) {
          const pair = await page.evaluate(() => {
            const button = key => document.querySelector(`[data-key="${key}"], [data-action="${key}"]`)
            const screen = button('expand'), pip = button('pip')
            const a = screen.getBoundingClientRect(), b = pip.getBoundingClientRect()
            return screen.nextElementSibling === pip && a.width > 0 && b.width > 0
              && Math.abs(a.y-b.y) < 1 && a.right <= b.x + 0.1 && b.x-a.right <= 16
          })
          assert(pair, context + ' Full screen and Picture in Picture should be adjacent')
        }
        const result = await page.evaluate(() => {
          const q = selector => document.querySelector(selector)
          const bounds = selector => q(selector).getBoundingClientRect().toJSON()
          const boxes = [...document.querySelectorAll('.bar button,.seek input,.title-logo,.media-subtitle,.ends-at')]
            .map(b => {
              const r = b.getBoundingClientRect()
              const top = document.elementFromPoint(r.x + r.width/2, r.y + r.height/2)
              return {label:b.ariaLabel || b.textContent.trim() || b.className, r:r.toJSON(),
                hit:!b.matches('button,input') || b.contains(top)}
            }).filter(b => b.r.width && b.r.height)
          return {boxes, background:getComputedStyle(q('.deck')).backgroundColor,
            seek:bounds('.seek'), identity:bounds('.player-identity'), transport:bounds('.transport'),
            toolbar:bounds('.toolbar'), tools:bounds('.playback-tools'), center:!!document.elementFromPoint(innerWidth/2, innerHeight/2)?.closest('.deck')}
        })
        if (process.env.BLUEFIN_LAYOUT_OUTPUT && !retired) {
          await page.screenshot({path:`${process.env.BLUEFIN_LAYOUT_OUTPUT}/${engine}-${id}-${width}.png`})
        }
        const {boxes, seek, identity, transport, toolbar, tools} = result
        assert.equal(result.background, 'rgba(0, 0, 0, 0)', context + ' unexpected outer card')
        assert(!result.center, context + ' controls intercepted a picture tap')
        assert.equal(boxes.some(b => b.label === 'Pause' || b.label === 'Play'), !retired, context)
        assert.equal(boxes.filter(b => b.label === 'Replay').length, retired ? 1 : 0, context)
        assert.equal(boxes.filter(b => b.label === 'Next episode').length, 1)
        assert.equal(boxes.filter(b => b.label === 'Skip intro').length, retired ? 0 : 1)
        for (const [index,{label,r,hit}] of boxes.entries()) {
          assert(r.left >= -0.1 && r.right <= width + 0.1 && r.top >= 0 && r.bottom <= height, context + ' outside ' + label)
          assert(hit, context + ' unreachable ' + label)
          for (const other of boxes.slice(index+1)) {
            const s = other.r
            const overlap = Math.min(s.right,r.right) - Math.max(s.left,r.left) > 1 && Math.min(s.bottom,r.bottom) - Math.max(s.top,r.top) > 1
            assert(!overlap, context + ' overlap ' + label + ' / ' + other.label)
          }
        }
        if (retired) {
          assert.equal(seek.height + transport.height, 0, context)
        } else if (width < height) {
          assert(identity.top > height * .54 && identity.bottom <= seek.y && seek.bottom <= transport.y && transport.bottom <= tools.y, context + ' portrait order')
        } else if (width >= 611) {
          assert(seek.x > transport.right && seek.right >= width - 20 - Math.max(0,(width-1280)/2), context + ' seek alignment')
        }
        assert(toolbar.top < height * .25, context + ' toolbar covers picture')
        console.log(context, boxes.length, 'visible items')
      }
    }
    await page.close()
  }
} finally {
  await browser.close()
}
