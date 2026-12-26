// Run with node tests/player-glass.mjs. Render the shipping controls over
// uniform frames so focus and label contrast are checked after compositing.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
const {chromium, webkit} = createRequire(import.meta.url)('playwright')
const asset = file => readFileSync(new URL('../assets/' + file, import.meta.url), 'utf8')
const engine = process.argv[2] ?? 'chromium'
const browser = await ({chromium, webkit})[engine].launch()
const page = await browser.newPage({viewport: {width: 390, height: 844}})
const luminance = rgb => {
  const [r,g,b] = rgb.map(c => c / 255).map(c => c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4)
  return .2126*r + .7152*g + .0722*b
}
try {
  for (const room of [false, true]) {
    const id = room ? 'bf-room' : 'bf-tv'
    const tray = room ? '#room-view' : '#bf-rooms'
    await page.setContent(`<!doctype html><style>${asset('media-dock.css')}</style>
      <div id="${id}" style="position:fixed;inset:0" data-glass data-ready ${room ? '' : 'data-flat data-edit'}>
        ${asset(room ? 'room.html' : 'television.html')}
      </div>`)
    await page.evaluate(selector => {
      for (const el of document.querySelectorAll('.tray')) el.hidden = !el.matches(selector)
      document.querySelector(selector + ' .room-mode button').setAttribute('aria-pressed','true')
    }, tray)
    const on = page.locator(tray + ' .room-mode button').first()
    assert(await on.isVisible())
    const style = await on.evaluate(b => {
      const s = getComputedStyle(b)
      return [s.color, s.backgroundColor, s.opacity]
    })
    assert.deepEqual(style,['rgb(255, 255, 255)', 'rgba(128, 136, 165, 0.43)', '1'])
    const fills = []
    for (const background of ['black','white']) {
      await page.evaluate(color => document.body.style.background = color, background)
      const bytes = await on.screenshot({animations:'disabled'})
      const rgb = await page.evaluate(async data => {
        const image = new Image()
        image.src = 'data:image/png;base64,' + data
        await image.decode()
        const ctx = document.createElement('canvas').getContext('2d')
        ctx.drawImage(image,0,0)
        return [...ctx.getImageData(11, Math.floor(image.height / 2), 1, 1).data].slice(0,3)
      }, bytes.toString('base64'))
      fills.push(rgb)
      const contrast = 1.05 / (luminance(rgb) + .05)
      console.log(engine, id, background, rgb, contrast.toFixed(2))
      assert(contrast >= 4.5)
      assert(rgb[2] > rgb[0] + 10 && rgb[2] < rgb[0] + 49, 'Expected the muted logo tint')
    }
    // A nearly opaque panel can pass contrast checks while hiding the movie.
    const change = fills[1].reduce((sum, c, i) => sum + c - fills[0][i], 0) / 3
    assert(change > 30, 'Scene should remain visible through the selection')
  }
} finally {
  await browser.close()
}
