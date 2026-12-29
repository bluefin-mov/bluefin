// Test the actual packaged module in two clean browser stores without a
// password manager. Only public enrollment messages cross the fixture pipe.
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'
import { once } from 'node:events'
import { strict as assert } from 'node:assert'
import { createRequire } from 'node:module'

import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const engine = process.argv[3]
assert(['chromium', 'webkit'].includes(engine))
const browserType = createRequire(import.meta.url)('playwright')[engine]
const root = resolve(process.argv[2])
const rules = readFileSync(join(root,'_headers'),'utf8').split('\n')
// A missing URL uses the fallback document. Rules limited to / and
// /index.html still allow the host to rewrite that response.
assert.equal(rules[0], '/*')
const headers = {}
for (const rule of rules.slice(1)) {
  if (!rule.startsWith('  ')) break
  const key = rule.indexOf(':')
  headers[rule.slice(2,key)] = rule.slice(key+1).trim()
}
assert.match(headers['Cache-Control'], /\bno-transform\b/)
assert.match(headers['Content-Security-Policy'], /script-src 'self' 'wasm-unsafe-eval';/)
const origin = 'https://bluefin.mov'
const mime = { '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json', '.svg': 'image/svg+xml', '.js': 'text/javascript', '.html': 'text/html', '.css': 'text/css', '.png': 'image/png', '.json': 'application/json' }
const browser = await browserType.launch(engine === 'webkit' ? {} : {
  args: ['--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader',
    '--enable-webgl', '--ignore-gpu-blocklist', '--enable-unsafe-webgpu',
    '--enable-features=Vulkan', '--disable-vulkan-surface']
})
const owner = spawn(process.argv[4], [], {stdio: ['pipe', 'pipe', 'inherit']})
const exit = once(owner, 'exit')
try {
  const events = createInterface({input: owner.stdout})[Symbol.asyncIterator]()
  const {account, head} = JSON.parse((await events.next()).value)
  for (const count of [2, 1]) {
    const context = await browser.newContext({
      serviceWorkers: 'block', viewport: {width: 390, height: 844},
      deviceScaleFactor: 3, isMobile: true, hasTouch: true
    })
    let external = 0
    await context.route('**/*', async route => {
      const request = route.request()
      const url = new URL(request.url())
      if (url.origin !== origin) {
        external++
        return route.abort()
      }
      const path = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
      if (request.method() !== 'GET' || url.search || request.postData() ||
          !existsSync(join(root, path))) return route.abort()
      await route.fulfill({path: join(root, path), headers,
        contentType: mime[extname(path)] || 'application/octet-stream'})
    })
    const page = await context.newPage()
    await page.addInitScript(() => {
      Object.defineProperty(globalThis, 'PublicKeyCredential', {value: undefined})
      Object.defineProperty(navigator, 'credentials', {value: undefined})
    })
    await page.goto(origin)
    for (let index = 0; index < count; index++) {
      if (index) await Promise.all([
        page.waitForEvent('load'),
        page.evaluate(() => dispatchEvent(new Event('bluefin-lock')))
      ])
      await page.locator('#browser-link').tap()
      await page.locator('body > canvas').first().waitFor()
      const request = await page.evaluate(async ({account, head}) => {
        if (globalThis.bluefinRemote || globalThis.bluefinSaveProfile ||
            navigator.credentials) throw Error('Unexpected browser authority')
        const boot = document.querySelector('script[src$="/boot.js"]').src
        const {webDeviceLinks} = await import(new URL('bluefin_gpui.js', boot))
        const input = JSON.stringify({operation: 'requestMembership',
          server: 'ab'.repeat(32), account, head})
        for (let i = 0; i < 80; i++) {
          try {
            return JSON.parse(await webDeviceLinks(input, true)).membershipRequest
          } catch (error) {
            if (!String(error).includes('Another device operation is still finishing')) throw error
            await new Promise(resolve => setTimeout(resolve, 50))
          }
        }
        throw Error('Device operation remained busy')
      }, {account, head})
      assert.equal(request.role, 'browser')
      owner.stdin.write(JSON.stringify(request) + '\n')
    }
    await context.close()
    assert.equal(external, 0)
  }
  owner.stdin.end()
  const result = (await events.next()).value
  assert.match(result, /^Verified browser request/)
  assert.equal((await exit)[0], 0)
  console.log(engine, result, 'No external requests.')
} finally {
  owner.kill()
  await browser.close()
}
