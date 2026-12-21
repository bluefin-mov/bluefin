// Run against the deployed static site with a disposable virtual passkey.
// node tests/browser-profile-media.mjs /path/to/matching/static-site
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {join} from 'node:path'
import {readdirSync} from 'node:fs'
const {chromium} = createRequire(import.meta.url)('playwright')
const dir = process.argv[2], origin = 'https://bluefin.mov'
const build = readdirSync(join(dir,'assets'))[0]
const snips = '/assets/'+build+'/snippets/'
const moduleUrl = snips+readdirSync(join(dir,snips)).find(x=>x.startsWith('bluefin-gpui-'))+'/site/files.js'
const browser = await chromium.launch({args:['--enable-unsafe-swiftshader','--use-angle=swiftshader','--enable-webgl']})
try {
  const ctx = await browser.newContext({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  const page = await ctx.newPage()
  page.setDefaultTimeout(30000)
  const errors = []
  page.on('pageerror',e=>errors.push(e.message))
  page.on('dialog',d=>{errors.push(d.message());return d.dismiss()})
  await ctx.route('**/*', route => {
    const req = route.request(), url = new URL(req.url())
    if (url.origin!==origin || req.method()!=='GET' || url.search || req.headers().authorization ||
        req.headers().cookie || req.postData()) return route.abort()
    return route.continue()
  })
  const cdp = await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{
    protocol:'ctap2',ctap2Version:'ctap2_1',transport:'internal',hasResidentKey:true,
    hasUserVerification:true,isUserVerified:true,automaticPresenceSimulation:true,hasPrf:true,hasHmacSecret:true}})
  async function unlock() {
    await page.locator('#unlock').click()
    await page.waitForFunction(()=>!document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    if ((await page.locator('#hint').textContent({timeout:200}).catch(()=>''))?.includes('finish setup')) {
      await page.locator('#unlock').click()
    }
    await page.locator('body > canvas').first().waitFor({state:'visible'})
    await page.waitForFunction(()=>!!navigator.serviceWorker.controller && !!globalThis.bluefinConnectStorage?.mediaKey)
    await page.evaluate(async path=>{window.files = await import(path)},moduleUrl)
  }
  await page.goto(origin)
  await unlock()
  const picker = page.waitForEvent('filechooser')
  await page.touchscreen.tap(169,32)
  const text = Buffer.from('Once upon a time\n\nLocal chapter')
  await (await picker).setFiles({name:'private-test-novel.txt',mimeType:'text/plain',buffer:text})
  await page.waitForFunction(()=>files.fileRows().includes('private-test-novel'))
  await page.evaluate(()=>files.requestSettings())
  await page.locator('#request-site input').fill('https://example.org/private-service/')
  await page.getByRole('button',{name:'Save',exact:true}).click()
  await page.waitForFunction(()=>bluefinPreferences.getItem('bluefin.gpui.requestSite')?.includes('private-service'))
  const file = await page.evaluate(()=>JSON.parse(files.fileRows())[0][0])
  await page.waitForTimeout(600)
  await page.reload()
  assert(!await page.evaluate(()=>!!globalThis.bluefinConnectStorage))
  await unlock()
  await page.waitForFunction(()=>files.fileRows().includes('private-test-novel'))
  assert.equal(await page.evaluate(id=>files.readTextFile(id),file),text.toString())
  assert.equal(await page.evaluate(()=>bluefinPreferences.getItem('bluefin.gpui.requestSite')),'https://example.org/private-service/')
  const stored = JSON.stringify(await ctx.storageState({indexedDB:true}))
  for (const secret of ['private-test-novel','private-service','Local chapter']) assert(!stored.includes(secret))
  assert.deepEqual(errors,[])
  console.log('Deployed mobile web layout, virtual passkey, import from toolbar, lock, unlock, local book and request-site recovery passed')
} finally {await browser.close()}

