// Private, local regression evidence. No account, relay, device or publication.
// node browser-custody.mjs chromium|webkit [site-assets-directory]
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
import {createHash} from 'node:crypto'
import {resolve, join} from 'node:path'
import {fileURLToPath} from 'node:url'
import {execFileSync} from 'node:child_process'

const root = fileURLToPath(new URL('../../../',import.meta.url))
const engine = process.argv[2]
const assets = resolve(process.argv[3] ?? fileURLToPath(new URL('../site/',import.meta.url)))
assert(['chromium', 'webkit'].includes(engine))
const source = readFileSync(join(assets, 'vault.js'))
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
try {
  const context = await browser.newContext({serviceWorkers:'block'})
  let unexpected = 0
  await context.route('**/*', route => {
    const url = new URL(route.request().url())
    if (url.origin !== 'https://client.example.org') {
      unexpected++
      return route.abort()
    }
    if (url.pathname === '/') return route.fulfill({contentType:'text/html',body:'<!doctype html><title>Local custody check</title>'})
    if (url.pathname === '/vault.js') return route.fulfill({contentType:'text/javascript',body:source})
    unexpected++
    return route.abort()
  })
  const page = await context.newPage()
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'credentials', {value:undefined})
    Object.defineProperty(globalThis, 'PublicKeyCredential', {value:undefined})
  })
  await page.goto('https://client.example.org/')
  const checks = await page.evaluate(async () => {
    const {browserProfile, temporaryProfile} = await import('/vault.js')
    const check = (ok, message) => { if (!ok) throw Error(message) }
    const rejected = async (action, message) => {
      let failed = false
      try { await action() } catch { failed = true }
      check(failed, message)
    }
    const installation = 'bluefin.restricted.v1'
    async function record(action) {
      const db = await new Promise((resolve,reject) => {
        const request = indexedDB.open(installation, 1)
        request.onsuccess = () => resolve(request.result)
        request.onerror = () => reject(request.error)
      })
      try {
        return await new Promise((resolve,reject) => {
          const tx = db.transaction('local', action ? 'readwrite' : 'readonly')
          const store = tx.objectStore('local')
          const request = action ? store.put(action, 'installation') : store.get('installation')
          tx.oncomplete = () => resolve(request.result)
          tx.onabort = () => reject(tx.error)
        })
      } finally { db.close() }
    }
    const first = await browserProfile(() => { throw Error('Unexpected initial conflict') })
    check(Object.isFrozen(first.connect) && first.connect.restricted, 'Restricted interface changed')
    check(Object.keys(first.connect).sort().join() === 'deviceKey,libraryKey,mediaKey,namespace,restricted', 'Unexpected Connect authority')
    for (const name of ['remote','updates','saveProfile','rejoin']) {
      check(!(name in first) && !(name in first.connect), 'Restricted profile inherited '+name)
    }
    const saved = await record()
    check(saved.key.algorithm.name === 'HKDF' && saved.key.usages.join() === 'deriveKey', 'Installation key scope changed')
    for (const key of [saved.key, first.connect.deviceKey, first.connect.libraryKey, first.connect.mediaKey]) {
      check(key instanceof CryptoKey && !key.extractable, 'Extractable key')
      await rejected(() => crypto.subtle.exportKey('raw', key), 'Raw key exported')
      await rejected(() => crypto.subtle.exportKey('jwk', key), 'JWK key exported')
    }
    const keys = [first.connect.deviceKey, first.connect.libraryKey, first.connect.mediaKey]
    const plain = new TextEncoder().encode('synthetic-purpose-isolation')
    for (let i=0; i<keys.length; i++) {
      check(keys[i].algorithm.name === 'AES-GCM' && keys[i].algorithm.length === 256 && [...keys[i].usages].sort().join() === 'decrypt,encrypt', 'Derived key scope changed')
      const iv = crypto.getRandomValues(new Uint8Array(12))
      const encrypted = await crypto.subtle.encrypt({name:'AES-GCM',iv}, keys[i], plain)
      const clear = await crypto.subtle.decrypt({name:'AES-GCM',iv}, keys[i], encrypted)
      check(new TextDecoder().decode(clear) === new TextDecoder().decode(plain), 'Own key cannot decrypt')
      for (let j=0; j<keys.length; j++) if (i !== j) {
        await rejected(() => crypto.subtle.decrypt({name:'AES-GCM',iv},keys[j],encrypted), 'Cross-purpose decryption accepted')
      }
    }
    const store = installation+'.'+saved.namespace
    first.preferences.setItem('bluefin.gpui.custodyFixture','synthetic-private-setting')
    await first.flush()
    const sealed = localStorage.getItem(store)
    check(!sealed.includes('synthetic-private-setting') && !sealed.includes('custodyFixture'), 'Settings leaked plaintext')
    const reopen = await browserProfile(() => {})
    check(reopen.connect.namespace === saved.namespace && reopen.preferences.getItem('bluefin.gpui.custodyFixture') === 'synthetic-private-setting', 'Saved state failed to reopen')
    const damaged = JSON.parse(sealed)
    const change = value => {
      const bytes = Uint8Array.from(atob(value), c=>c.charCodeAt(0))
      bytes[0] ^= 1
      return btoa(String.fromCharCode(...bytes))
    }
    const variants = [
      JSON.stringify({...damaged, body:change(damaged.body)}),
      JSON.stringify({...damaged, iv:change(damaged.iv)}),
      JSON.stringify({...damaged, body:damaged.body.slice(4)}),
      '{'
    ]
    for (const value of variants) {
      localStorage.setItem(store,value)
      await rejected(() => browserProfile(() => {}), 'Damaged settings accepted')
      check(localStorage.getItem(store) === value, 'Failed open silently replaced evidence')
    }
    localStorage.setItem(store,sealed)
    const other = {...saved, namespace:(saved.namespace[0] === 'A' ? 'B' : 'A')+saved.namespace.slice(1)}
    const otherStore = installation+'.'+other.namespace
    await record(other)
    localStorage.setItem(otherStore,sealed)
    await rejected(() => browserProfile(() => {}), 'Settings accepted under substituted namespace')
    check(localStorage.getItem(otherStore) === sealed, 'Namespace failure replaced state')
    await record(saved)
    localStorage.removeItem(otherStore)
    let conflicts = 0
    const winner = await browserProfile(() => { throw Error('Winner conflicted') })
    const stale = await browserProfile(() => { conflicts++ })
    winner.preferences.setItem('bluefin.gpui.custodyFixture','new-value')
    await winner.flush()
    const latest = localStorage.getItem(store)
    stale.preferences.setItem('bluefin.gpui.custodyFixture','stale-value')
    await stale.flush()
    check(conflicts === 1 && localStorage.getItem(store) === latest, 'Stale writer replaced current settings')
    await rejected(() => stale.preferences.setItem('bluefin.gpui.custodyFixture','another-value'), 'Failed writer remained usable')
    const deleted = await browserProfile(() => { conflicts++ })
    localStorage.removeItem(store)
    deleted.preferences.setItem('bluefin.gpui.custodyFixture','resurrected-value')
    await deleted.flush()
    check(conflicts === 2 && localStorage.getItem(store) === null, 'Stale writer resurrected deleted settings')
    const invalid = [
      {...saved, namespace:'invalid'},
      {...saved, key:await crypto.subtle.importKey('raw',new Uint8Array(32),'HKDF',false,['deriveBits'])},
      {...saved, key:await crypto.subtle.generateKey({name:'AES-GCM',length:256},false,['encrypt','decrypt'])}
    ]
    for (const value of invalid) {
      await record(value)
      await rejected(() => browserProfile(() => {}), 'Invalid installation accepted')
      check((await record()).namespace === value.namespace, 'Invalid installation silently reset')
    }
    await record(saved)
    const temporary = temporaryProfile()
    check(Object.keys(temporary.connect).join() === 'temporary', 'Temporary profile inherited keys')
    return {nonextractableKeys:4,crossPurposeRejections:6,damagedStateRejections:4,namespaceSubstitutionRejections:1,staleWriteRejections:2,invalidInstallationRejections:3,providerAvailable:!!navigator.credentials}
  })
  assert.equal(checks.providerAvailable,false)
  assert.equal(unexpected,0)
  assert.deepEqual(errors,[])
  console.log(JSON.stringify({schema:'bluefin-local-browser-custody/v1',base_revision:execFileSync('git',['rev-parse','HEAD'],{cwd:root,encoding:'utf8'}).trim(),engine,version:browser.version(),source_sha256:createHash('sha256').update(source).digest('hex'),checks,unexpectedRequests:unexpected,limits:['JavaScript module only; not a WASM or deployed-site result.','No physical native approval, issuer withdrawal, hardware custody, recovery or publication qualification.']}))
  await context.close()
} finally { await browser.close() }
