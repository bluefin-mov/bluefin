// Opt-in two-browser test. Read a real rendered QR in memory and send only
// ephemeral game traffic through Connect. Never record a trace or invitation.
import {createRequire} from 'node:module'
import {readFileSync, existsSync} from 'node:fs'
import {extname, join, resolve} from 'node:path'
const require = createRequire(import.meta.url)
const {chromium} = require('playwright')
const {PNG} = require('pngjs')
const {QRCodeReader, BinaryBitmap, HybridBinarizer, RGBLuminanceSource} = require('@zxing/library')
const site = resolve(process.argv[2])
const scale = Number(process.argv[3] || 1)
if (![1, 2].includes(scale)) throw Error('Expected pixel ratio 1 or 2')
const origin = 'https://bluefin.mov'
const headers = {}
for (const line of readFileSync(join(site, '_headers'), 'utf8').split('\n').slice(1)) {
  if (!line.startsWith('  ')) break
  const i = line.indexOf(':')
  headers[line.slice(2, i)] = line.slice(i + 1).trim()
}
const mime = {
  '.woff2':'font/woff2', '.webmanifest':'application/manifest+json', '.svg':'image/svg+xml',
  '.js':'text/javascript', '.html':'text/html', '.css':'text/css', '.png':'image/png', '.json':'application/json',
}
const browser = await chromium.launch({args:['--enable-unsafe-swiftshader', '--use-angle=swiftshader', '--enable-webgl']})
let step = 'load', errors = 0
async function screen() {
  const ctx = await browser.newContext({
    viewport:{width:390, height:844}, deviceScaleFactor:scale, hasTouch:true, isMobile:true, serviceWorkers:'block',
  })
  await ctx.route('**/*', route => {
    const request = route.request()
    const url = new URL(request.url())
    if (request.method() !== 'GET' || url.search || url.hash) return route.abort()
    if (/^https:\/\/(use1-1|usw1-1)\.relay\.n0\.iroh\.link\/ping$/.test(url.href)) return route.continue()
    const path = join(site, url.pathname === '/' ? 'index.html' : url.pathname)
    if (url.origin !== origin || !existsSync(path)) return route.abort()
    return route.fulfill({path, headers, contentType:mime[extname(path)] || 'application/octet-stream'})
  })
  const page = await ctx.newPage()
  page.setDefaultTimeout(60000)
  page.on('pageerror', () => errors++)
  return page
}
async function scan(page) {
  for (let n = 0; n < 12; n++) {
    await page.waitForTimeout(1500)
    const {data, width, height} = PNG.sync.read(await page.screenshot())
    const gray = Uint8ClampedArray.from({length:width * height}, (_, i) => data[4 * i + 1])
    const pixels = new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(gray, width, height)))
    let link
    try { link = new QRCodeReader().decode(pixels).getText() }
    catch { continue }
    if (!/^https:\/\/bluefin\.mov\/play\.html#bfg1-[A-Za-z0-9_-]{128}$/.test(link)) throw Error()
    return link
  }
  throw Error()
}
try {
  const host = await screen()
  const cdp = await host.context().newCDPSession(host)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', {options:{
    protocol:'ctap2', ctap2Version:'ctap2_1', transport:'internal', hasResidentKey:true,
    hasUserVerification:true, isUserVerified:true, automaticPresenceSimulation:true, hasPrf:true, hasHmacSecret:true,
  }})
  await host.goto(origin + '/#games')
  await host.locator('#unlock').click()
  await host.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
  if ((await host.locator('#hint').textContent({timeout:200}).catch(() => ''))?.includes('finish setup')) {
    await host.locator('#unlock').click()
  }
  await host.locator('body > canvas').first().waitFor({state:'visible'})
  await host.waitForTimeout(1250)
  step = 'open phone picker'
  for (let i = 0; i < 6; i++) {
    await host.keyboard.press('ArrowRight')
    await host.waitForTimeout(180)
  }
  await host.waitForTimeout(900)
  await host.touchscreen.tap(229, 206)
  await host.waitForFunction(() => window.bluefinPlayingGame === true)
  step = 'scan staged invitation'
  const link = await scan(host)
  const guest = await screen()
  step = 'join'
  await guest.goto(link)
  await guest.tap('#join')
  if (await guest.evaluate(() => location.hash)) throw Error()
  step = 'select game'
  await guest.getByRole('button', {name:/Signal Lane/}).tap()
  step = 'play'
  await guest.getByRole('heading', {name:'Player 1 controller'}).waitFor()
  await guest.tap('[data-pad="16"]')
  await guest.waitForTimeout(600)
  await guest.tap('#leave')
  if (errors) throw Error()
  console.log('Passed game selection, controller and leave in separate browser profiles at pixel ratio', scale)
} catch {
  console.error('Live session stopped during', step)
  process.exitCode = 1
} finally {
  await browser.close()
}
