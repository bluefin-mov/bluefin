// Run against a staged static build with a fresh context, no DNS or sign-in.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, resolve, extname } from 'node:path'

const [root, engine = 'chromium'] = process.argv.slice(2)
const site = resolve(root)
const origin = 'https://bluefin.mov'
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
const pages = ['privacy', 'terms', 'copyright']
const mime = {'.css':'text/css', '.html':'text/html'}
try {
  for (const width of [320, 1280]) {
    const ctx = await browser.newContext({javaScriptEnabled:false, viewport:{width,height:700}})
    const requests = []
    await ctx.route('**/*', async route => {
      const url = new URL(route.request().url())
      requests.push(url.href)
      if (url.origin !== origin || !/^\/(legal\.css|(privacy|terms|copyright)\.html)$/.test(url.pathname))
        return route.abort()
      await route.fulfill({path:join(site,url.pathname),contentType:mime[extname(url.pathname)]})
    })
    const page = await ctx.newPage()
    for (const name of pages) {
      const path = '/' + name + '.html'
      assert(readFileSync(join(site,'index.html'),'utf8').includes('href="' + path + '"'))
      if (name === 'privacy') await page.goto(origin + path)
      else await page.locator('nav a[href="' + path + '"]').click()
      await page.waitForURL(origin + path)
      await page.reload()
      assert(await page.locator('h1').isVisible())
      assert.equal(await page.locator('[aria-current]').getAttribute('href'),path)
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
      assert(await page.locator('footer a[href="/"]').isVisible())
    }
    assert(requests.includes(origin + '/legal.css'))
    assert(requests.every(s => s.startsWith(origin + '/')))
    await ctx.close()
  }
  console.log(engine,'verified public policies, navigation and reload at 320 and 1280px with JavaScript off')
} finally {
  await browser.close()
}
