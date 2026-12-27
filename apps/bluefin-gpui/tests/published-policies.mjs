// Explicit live check. Only public GETs in a fresh browser, no credentials.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { gunzipSync } from 'node:zlib'
import { createRequire } from 'node:module'
import { join, resolve } from 'node:path'

if (process.argv.length !== 3) throw Error('Supply the published static build directory')
const site = resolve(process.argv[2])
const id = JSON.parse(readFileSync(join(site, 'manifest.webmanifest'))).bluefin.id
assert.match(id, /^[0-9a-f]{24}$/)
const base = 'https://bluefin.mov'
const pages = ['privacy', 'terms', 'copyright']
const files = [...pages.map(name => name + '.html'), 'legal.css', 'font-notices.txt', 'LICENSE',
  'manifest.webmanifest', 'assets/' + id + '/source.tar.gz', 'assets/' + id + '/bluefin.wasm.bin']
const brotli = 'assets/' + id + '/bluefin.wasm.br.bin'
const desktop = 'assets/' + id + '/desktop.bin'
for (const path of [brotli, desktop]) if (existsSync(join(site, path))) files.push(path)
const {chromium} = createRequire(import.meta.url)('playwright')
const browser = await chromium.launch()
try {
  const context = await browser.newContext({serviceWorkers:'block', viewport:{width:390, height:844}})
  let unexpected = 0
  await context.route('**/*', route => {
    const request = route.request()
    const target = new URL(request.url())
    if (request.method() === 'GET' && target.origin === base && !target.pathname.startsWith('/cdn-cgi/rum'))
      return route.continue()
    unexpected++
    return route.abort()
  })
  const page = await context.newPage()
  const home = await page.goto(base, {waitUntil:'domcontentloaded'})
  assert.equal(home.status(), 200)
  assert.equal(home.headers()['referrer-policy'], 'no-referrer')
  await page.locator('#about').click()
  for (const name of pages) {
    assert(await page.locator('#privacy a[href="/' + name + '.html"]').isVisible())
  }
  for (const file of files) {
    const hash = await page.evaluate(async file => {
      const response = await fetch('/' + file, {cache:'no-store', credentials:'omit'})
      if (response.status !== 200) throw Error('Asset status ' + response.status)
      if (file.endsWith('.br.bin') && response.headers.get('content-encoding') !== 'br')
        throw Error('Brotli response is missing its encoding')
      const digest = await crypto.subtle.digest('SHA-256', await response.arrayBuffer())
      return [...new Uint8Array(digest)].map(x => x.toString(16).padStart(2, '0')).join('')
    }, file)
    const expected = file === brotli
      ? gunzipSync(readFileSync(join(site, 'assets', id, 'bluefin.wasm.bin')))
      : readFileSync(join(site, file))
    assert.equal(hash, createHash('sha256').update(expected).digest('hex'), file)
  }
  const edition = await page.evaluate(async () => {
    const get = path => fetch('/catalog/' + path, {credentials:'omit', cache:'no-store'})
    const us = (await (await get('country')).text()) === 'US'
    const response = await get('books/11')
    await response.body?.cancel()
    return {us, status:response.status, cache:response.headers.get('cache-control'),
      unknown:(await get('books/100')).status}
  })
  assert.equal(edition.cache, 'no-store')
  assert.equal(edition.status, edition.us ? 200 : 403)
  assert.equal(edition.unknown, 404)
  await page.locator('#privacy a[href="/privacy.html"]').click()
  for (const name of pages) {
    if (name !== 'privacy') await page.locator('nav a[href="/' + name + '.html"]').click()
    await page.reload()
    assert(await page.locator('h1').isVisible())
    assert.equal(await page.locator('[aria-current]').getAttribute('href'), '/' + name + '.html')
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
  }
  assert.equal(unexpected, 0, 'Unexpected third-party, analytics or non-GET traffic')
  console.log('Verified published build', id, files.length, 'hashes, policy links and book status', edition.status)
} finally {
  await browser.close()
}
