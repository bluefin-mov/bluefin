// Test the actual non-static release used by native WebKit and WebView.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'

const root = resolve(process.argv[2])
const browser = await createRequire(import.meta.url)('playwright').chromium.launch()
const origin = 'https://viewer.example.org'
try {
  const page = await browser.newPage({viewport:{width:390, height:760}, reducedMotion:'reduce'})
  const errors = [], assets = []
  page.on('pageerror', e => errors.push(e.message))
  // No real relay or personal device participates in this boot check.
  await page.routeWebSocket(/.*/, ws => { ws.onMessage(() => {}) })
  await page.route('**/*', route => {
    const url = new URL(route.request().url())
    if (url.origin !== origin || !/^\/[a-zA-Z0-9_./-]+$/.test(url.pathname)) return route.abort()
    assets.push(url.pathname)
    return route.fulfill({path:resolve(root, url.pathname.slice(1))})
  })
  await page.goto(origin + '/remote.html')
  assert.deepEqual(assets, ['/remote.html', '/remote-entry.js'])
  await page.getByRole('button', {name:'View a screen'}).click()
  const dialog = page.getByRole('dialog')
  await dialog.waitFor()
  assert.equal(await dialog.getByText('Share this screen').count(), 0)
  assert.equal(await page.locator('canvas, iframe').count(), 0)
  assert(assets.includes('/bluefin_gpui_bg.wasm'))
  await dialog.getByRole('button', { name:/Disconnect|Close/ }).click()
  await dialog.waitFor({state:'detached'})
  assert.deepEqual(errors, [])
  assert(await page.getByText('Reopen Remote').isVisible())
  console.log('Hosted Remote opened on demand and closed without starting the library')
} finally {
  await browser.close()
}
