// Run with Node and Playwright. Use a new browser context, no real credentials.
// node tests/profile-browser.mjs <build directory|--live|--portable> <firefox|chrome|webkit|chromium>
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {extname, join} from 'node:path'
import {readFileSync, existsSync, readdirSync} from 'node:fs'
import {createHash} from 'node:crypto'
const [target, engine] = process.argv.slice(2)
const portable = target === '--portable'
const local = !portable && target !== '--live'
const origin = portable ? 'http://localhost:48327' : 'https://bluefin.mov'
const playwright = createRequire(import.meta.url)('playwright')
const browser = await playwright[engine === 'chrome' ? 'chromium' : engine].launch(
  engine === 'chrome' ? {channel:'chrome'} : {})
const store = 'bluefin.browser.v1'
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
async function player(page) {
  await page.waitForFunction(() => !document.querySelector('#gate') && document.querySelector('body > canvas')?.width > 0)
}
try {
  console.log(process.platform, engine, browser.version(), portable ? 'portable' : 'website')
  const page = await session()
  await page.goto(origin)
  if (!portable) {
    assert.deepEqual((await page.locator('#gate nav button').allTextContents()).map(s=>s.trim()),
      ['Add to Home Screen','Privacy'])
    await page.click('#install')
    const includesDesktop = !local || readdirSync(join(target, 'assets'))
      .some(build => existsSync(join(target, 'assets', build, 'desktop.bin')))
    if (includesDesktop) {
      assert(await page.isVisible('#desktop-file[download="Bluefin-Desktop.zip"]'))
    } else {
      assert(await page.isVisible('#desktop-file[href="https://bluefin.mov/#desktop"]:not([download])'))
    }
    if (process.env.BLUEFIN_DESKTOP_SHA256 && !local) {
      const ready = page.waitForEvent('download')
      await page.click('#desktop-file')
      const file = await ready
      assert.equal(file.suggestedFilename(), 'Bluefin-Desktop.zip')
      assert.equal(createHash('sha256').update(readFileSync(await file.path())).digest('hex'), process.env.BLUEFIN_DESKTOP_SHA256)
    }
    await page.keyboard.press('Escape')
  }
  assert.equal(await page.locator('input[type=password]').count(), 0)
  await page.context().close()

  const unavailable = await session()
  await unavailable.addInitScript(() => Object.defineProperty(window,'PublicKeyCredential',{value:undefined}))
  await unavailable.goto(origin)
  await unavailable.waitForSelector('#unlock:enabled')
  assert.equal(await unavailable.innerText('#unlock'), 'Connect for this session')
  assert.equal(await unavailable.locator('#existing:visible, #restore:visible, #session:visible').count(), 0)
  assert(!await unavailable.isVisible('body > canvas'))
  await unavailable.click('#unlock')
  await player(unavailable)
  assert(await unavailable.evaluate(key => {
    const access = globalThis.bluefinConnectStorage
    return access?.temporary === true && Object.keys(access).length === 1 &&
      !globalThis.bluefinRemote && !globalThis.bluefinSaveProfile && !localStorage.getItem(key)
  }, store))
  await unavailable.context().close()

  if (['chrome','chromium'].includes(engine)) {
    for (const hasPrf of [false,true]) {
      const p = await session()
      const cdp = await p.context().newCDPSession(p)
      await cdp.send('WebAuthn.enable')
      const {authenticatorId} = await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{
        protocol:'ctap2',ctap2Version:'ctap2_1',transport:'internal',hasResidentKey:true,
        hasUserVerification:true,isUserVerified:true,automaticPresenceSimulation:true,hasPrf,hasHmacSecret:hasPrf
      }})
      await p.goto(origin)
      const advance = async () => {
        await p.click('#unlock')
        await p.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
      }
      await advance()
      if (await p.isVisible('#unlock')) {
        await p.reload()
        if (!hasPrf) {
          // Keep the public ID and flags intact, corrupt only the signature.
          await p.evaluate(() => {
            const get = navigator.credentials.get.bind(navigator.credentials)
            Object.defineProperty(navigator.credentials,'get',{configurable:true,value:async options=>{
              const credential = await get(options)
              const bytes = new Uint8Array(credential.response.signature)
              bytes[bytes.length - 1] ^= 1
              Object.defineProperty(credential.response,'signature',{value:bytes.buffer})
              return credential
            }})
          })
          await advance()
          assert(await p.isVisible('#notice:not(:empty)'))
          assert(!await p.isVisible('body > canvas'))
          await p.reload()
        }
        await advance()
      }
      if (!hasPrf) {
        assert.match(await p.locator('#unlock').innerText(),/Continue for this session/)
        await advance()
      }
      await player(p)
      assert.equal((await cdp.send('WebAuthn.getCredentials',{authenticatorId})).credentials.length,1)
      await p.evaluate(() => bluefinPreferences.setItem('bluefin.gpui.compatibility','test preference'))
      if (hasPrf) await p.waitForFunction(key=>JSON.parse(localStorage.getItem(key)).ciphertext.length>66,store)
      const saved = await p.evaluate(key=>localStorage.getItem(key),store)
      assert.equal(Boolean(saved),hasPrf)
      assert(!saved?.includes('test preference'))
      await p.reload()
      assert(!await p.isVisible('body > canvas'))
      await advance()
      if (!hasPrf) await advance()
      await player(p)
      assert.equal(await p.evaluate(()=>bluefinPreferences.getItem('bluefin.gpui.compatibility')),hasPrf?'test preference':null)
      await p.context().close()
      console.log('CTAP2 user verification, lock and reopen passed',hasPrf?'with PRF':'with signed temporary session')
    }
  }
  {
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
          return {rawId:id.buffer,response:{userHandle:create ? null : new Uint8Array([251,255]).buffer,clientDataJSON:new TextEncoder().encode(JSON.stringify(data))},
            getClientExtensionResults:()=>!create && supported ? {prf:{results:{first:new Uint8Array(32).fill(42).buffer}}} : {}}
        }
        Object.defineProperty(window,'PublicKeyCredential',{configurable:true,value:class {
          static signalCurrentUserDetails(details) {
            sessionStorage.details = JSON.stringify(details)
            return new Promise(() => {})
          }
        }})
        Object.defineProperty(navigator,'credentials',{configurable:true,value:{
          async create({publicKey}) {
            sessionStorage.label = JSON.stringify([publicKey.user.name,publicKey.user.displayName,publicKey.user.id.byteLength])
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
      assert.deepEqual(await p.locator('#gate nav button:visible').evaluateAll(nodes => nodes.map(n=>n.id)), ['about'])
      await p.click('#unlock')
      await p.waitForFunction(() => document.querySelector('#unlock').textContent.includes('Finish'))
      await p.reload()
      await p.click('#unlock')
      if (supported) {
        await player(p)
        await p.reload()
        assert(!await p.isVisible('#existing'))
        await p.click('#unlock')
        await player(p)
      } else {
        await p.waitForSelector('#notice:not(:empty)')
        assert.equal(await p.evaluate(k => localStorage.getItem(k), store),null)
        await p.click('#unlock')
        await p.waitForSelector('#notice:not(:empty)')
        assert(!await p.isVisible('body > canvas'))
      }
      assert.deepEqual(await p.evaluate(() => JSON.parse(sessionStorage.label)), ['Bluefin','Bluefin',32])
      assert.deepEqual(await p.evaluate(() => JSON.parse(sessionStorage.details || 'null')),
        supported ? {rpId:new URL(origin).hostname,userId:'-_8',name:'Bluefin',displayName:'Bluefin'} : null)
      assert.equal(await p.evaluate(() => sessionStorage.creates), '1')
      await p.context().close()
    }
    console.log('No duplicate registration after reload, PRF on get, absent PRF and installation signal passed')
  }
  assert.deepEqual(errors,[])
} finally { await browser.close() }
