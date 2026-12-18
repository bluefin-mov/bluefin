// Usage: node tests/tab-return.mjs <site> [webkit]
// No credential is created. Every tab uses the packaged policy and a fresh context.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync, existsSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
const engine = process.argv[3] || 'chromium'
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
const root = resolve(process.argv[2])
const headers = {}
for (const line of readFileSync(join(root, '_headers'), 'utf8').split('\n').slice(1)) {
  if (!line.startsWith('  ')) break
  const i = line.indexOf(':')
  headers[line.slice(2,i)] = line.slice(i+1).trim()
}
const mime = { '.html':'text/html', '.js':'text/javascript', '.css':'text/css', '.svg':'image/svg+xml', '.woff2':'font/woff2', '.png':'image/png', '.webmanifest':'application/manifest+json' }
const origin = 'https://bluefin.mov'
try {
  for (const fault of ['style.css','startup.js','boot.js','retired','restore','missing-page']) {
    const context = await browser.newContext({viewport:{width:390,height:844},colorScheme:'light',serviceWorkers:'block'})
    const page = await context.newPage()
    const errors = []
    let visits = 0, recovered = false
    page.on('pageerror', e => errors.push(e.message))
    page.on('console', e => { if (/Content Security Policy/i.test(e.text())) errors.push(e.text()) })
    await page.route('**/*',route=>{
      const url = new URL(route.request().url())
      if (url.origin !== origin) return route.abort()
      const file = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
      if (file === 'index.html') visits++
      if ((fault==='retired' && !recovered && file.startsWith('assets/')) ||
          (visits===1 && file.endsWith('/'+fault))) return route.fulfill({status:404,body:''})
      if (!existsSync(join(root,file))) return route.abort()
      return route.fulfill({path:join(root,file),headers,contentType:mime[extname(file)]})
    })
    if (fault==='missing-page') {
      await page.goto(origin+'/404.html')
      assert(await page.locator('#arrival img').evaluate(e=>e.complete && e.naturalWidth>0))
      await page.locator('#arrival a').click()
    } else await page.goto(origin,{waitUntil:'commit'})
    const ready = () => page.waitForFunction(()=>!document.documentElement.hasAttribute('data-arriving') &&
      !!document.querySelector('#bluefin-theme')?.sheet && document.querySelector('#unlock')?.offsetHeight>25 &&
      !document.querySelector('#unlock span').textContent.includes('Checking'),null,{timeout:16000})
    if (fault==='retired') {
      await page.waitForFunction(()=>document.querySelector('html[data-retry] #arrival a')?.offsetWidth>0 && sessionStorage.length>0)
      await page.waitForFunction(()=>performance.getEntriesByType('navigation')[0]?.type==='reload')
      await page.locator('html[data-retry] #arrival a').waitFor({state:'visible'})
      assert.equal(visits,2)
      assert.equal(await page.locator('#gate').isVisible(),false)
      assert(await page.locator('#arrival img').evaluate(e=>e.complete && e.naturalWidth>0))
      assert.equal(await page.evaluate(()=>getComputedStyle(document.documentElement).backgroundColor),'rgb(193, 201, 208)')
      recovered = true
      await page.locator('#arrival a').click()
    }
    await ready()
    if (fault==='restore') {
      assert.equal(visits,1)
      await page.evaluate(()=>{
        window.dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}))
        window.dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}))
      })
      await page.waitForFunction(()=>performance.getEntriesByType('navigation')[0]?.type==='reload')
      await ready()
    }
    assert.equal(visits,fault==='retired'?3:fault==='missing-page'?1:2)
    assert.equal(await page.locator('#arrival').isVisible(),false)
    assert.deepEqual(errors,[])
    console.log(engine, fault, 'recovered', visits)
    await context.close()
  }
} finally { await browser.close() }
