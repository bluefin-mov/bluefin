// Run with Node and Playwright. Use a new browser context, no real credentials.
// node tests/profile-browser.mjs <build directory|--live|--portable> <firefox|chrome|webkit|chromium>
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {extname, join} from 'node:path'
import {readFileSync, existsSync} from 'node:fs'
import {createHash} from 'node:crypto'
const [target, engine] = process.argv.slice(2)
const portable = target === '--portable'
const local = !portable && target !== '--live'
const origin = portable ? 'http://localhost:48327' : 'https://bluefin.mov'
const playwright = createRequire(import.meta.url)('playwright')
const browser = await playwright[engine === 'chrome' ? 'chromium' : engine].launch(
  engine === 'chrome' ? {channel:'chrome'} : {})
const store = 'bluefin.browser.v1'
const testPhrase = 'a temporary local test phrase 324'
const errors = []
async function session() {
  const page = await browser.newPage({serviceWorkers:'block'})
  page.setDefaultTimeout(25000)
  page.on('pageerror', e => errors.push(e.message.slice(0,150)))
  const headers = {}
  if (local) {
    for (const line of readFileSync(join(target,'_headers'),'utf8').split('\n').slice(1)) {
      if (!line.startsWith('  ')) break
      const i = line.indexOf(':')
      headers[line.slice(2,i)] = line.slice(i+1).trim()
    }
  }
  // No profile data, telemetry or live media providers in this test.
  await page.route('**/*', route => {
    const req = route.request()
    const url = new URL(req.url())
    if (url.origin !== origin || req.method() !== 'GET' || req.postData()) return route.abort()
    if (!local) return route.continue()
    const name = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
    const path = join(target,name)
    const types = {'.js':'text/javascript','.html':'text/html','.css':'text/css','.png':'image/png',
      '.svg':'image/svg+xml','.webmanifest':'application/manifest+json','.woff2':'font/woff2','.json':'application/json'}
    if (!existsSync(path)) return route.abort()
    return route.fulfill({path,headers,contentType:types[extname(path)] || 'application/octet-stream'})
  })
  return page
}
async function submit(page, value) {
  await page.locator('#phrase').fill(value)
  if (await page.locator('#repeat').isVisible()) await page.locator('#repeat').fill(value)
  await page.locator('#phrase-submit').click()
}
async function player(page) {
  await page.waitForFunction(() => !document.querySelector('#gate') && document.querySelector('body > canvas')?.width > 0)
}
try {
  console.log(process.platform, engine, browser.version(), portable ? 'portable' : 'website')
  const page = await session()
  await page.goto(origin)
  if (!portable) {
    await page.click('#desktop')
    assert(await page.isVisible('#desktop-file[download="Bluefin-Desktop.zip"]'))
    if (process.env.BLUEFIN_DESKTOP_SHA256 && !local) {
      const ready = page.waitForEvent('download')
      await page.click('#desktop-file')
      const file = await ready
      assert.equal(file.suggestedFilename(), 'Bluefin-Desktop.zip')
      assert.equal(createHash('sha256').update(readFileSync(await file.path())).digest('hex'), process.env.BLUEFIN_DESKTOP_SHA256)
    }
    await page.keyboard.press('Escape')
  }
  await page.waitForSelector('#unlock:enabled')
  if (await page.isVisible('#passphrase')) await page.click('#passphrase')
  else await page.click('#unlock')
  await submit(page, testPhrase)
  await player(page)
  await page.evaluate(() => bluefinPreferences.setItem('bluefin.gpui.compatibility', 'encrypted test preference'))
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key)).ciphertext.length > 66, store)
  const saved = await page.evaluate(key => localStorage.getItem(key), store)
  assert(!saved.includes(testPhrase) && !saved.includes('encrypted test preference'))
  await page.reload()
  assert(!await page.isVisible('#existing'))
  await page.click('#unlock')
  await submit(page, 'this is the wrong passphrase')
  await page.waitForSelector('#notice:not(:empty)')
  assert.equal(await page.evaluate(key => localStorage.getItem(key), store),saved)
  assert.equal(await page.evaluate(() => typeof window.bluefinPreferences),'undefined')
  await page.click('#unlock')
  await submit(page, testPhrase)
  await player(page)
  assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.compatibility')), 'encrypted test preference')
  await page.context().close()
  console.log('Encrypted profile setup, failed unlock, reopen and render passed')
  if (!portable) {
    // Model the two distinct authenticator outcomes with deterministic
    // responses. Actual CTAP2 PRF and user verification run in static-browser.
    for (const supported of [false,true]) {
      const p = await session()
      await p.addInitScript(supported => {
        const id = new Uint8Array([91,63,127,211])
        const encode = bytes => btoa(String.fromCharCode(...bytes)).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'')
        function result(publicKey, create) {
          if (!create && publicKey.allowCredentials?.length && encode(publicKey.allowCredentials[0].id)!==encode(id)) throw Error('Wrong credential')
          const data = {origin:location.origin,type:create?'webauthn.create':'webauthn.get',challenge:encode(publicKey.challenge)}
          return {rawId:id.buffer,response:{clientDataJSON:new TextEncoder().encode(JSON.stringify(data))},
            getClientExtensionResults:()=>!create && supported ? {prf:{results:{first:new Uint8Array(32).fill(42).buffer}}} : {}}
        }
        Object.defineProperty(window,'PublicKeyCredential',{configurable:true,value:class {}})
        Object.defineProperty(navigator,'credentials',{configurable:true,value:{
          async create({publicKey}) {
            sessionStorage.creates = Number(sessionStorage.creates || 0) + 1
            return result(publicKey,true)
          },
          async get({publicKey}) { return result(publicKey,false) }
        }})
        Object.defineProperty(navigator,'getInstalledRelatedApps',{value:async()=>[
          {platform:'webapp',url:location.origin+'/manifest.webmanifest',id:location.origin+'/'}
        ]})
      }, supported)
      await p.goto(origin)
      await p.waitForSelector('#install[hidden]',{state:'attached'})
      assert(await p.isVisible('#desktop'))
      await p.click('#unlock')
      await p.waitForFunction(() => document.querySelector('#unlock').textContent.includes('Finish'))
      await p.reload()
      await p.click('#unlock')
      if (supported) {
        await player(p)
        await p.reload()
        assert(!await p.isVisible('#passphrase'))
        await p.click('#unlock')
        await player(p)
      } else {
        await p.waitForSelector('#notice:not(:empty)')
        assert.equal(await p.evaluate(k => localStorage.getItem(k), store),null)
        await p.click('#unlock')
        await p.waitForSelector('#phrase:visible')
      }
      assert.equal(await p.evaluate(() => sessionStorage.creates), '1')
      await p.context().close()
    }
    console.log('No duplicate registration after reload, PRF on get, absent PRF and installation signal passed')
  }
  assert.deepEqual(errors,[])
} finally { await browser.close() }
