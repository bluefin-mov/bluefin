// Exercise the actual passkey extension on a disposable virtual authenticator.
// No remote peer, app server, library, PRF shim or pre-existing account.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const browser = await createRequire(import.meta.url)('playwright').chromium.launch()
const origin = 'https://bluefin.example.org'
const source = readFileSync(process.argv[2] ? resolve(process.argv[2]) : new URL('../site/vault.js',import.meta.url))
try {
  const page = await browser.newPage()
  const session = await page.context().newCDPSession(page)
  await session.send('WebAuthn.enable')
  await session.send('WebAuthn.addVirtualAuthenticator', {options: {
    protocol:'ctap2', ctap2Version:'ctap2_1', transport:'internal', hasResidentKey:true,
    hasUserVerification:true, isUserVerified:true, automaticPresenceSimulation:true, hasPrf:true, hasHmacSecret:true,
  }})
  await page.route('**/*', r => {
    const url = r.request().url()
    if (url === origin + '/') return r.fulfill({body:'<!doctype html><title>Profile test</title>',contentType:'text/html'})
    if (url === origin + '/vault.js') return r.fulfill({body: source,contentType:'text/javascript'})
    return r.abort()
  })
  await page.goto(origin)
  const ok = await page.evaluate(async () => {
    const {openProfile} = await import('/vault.js')
    async function enter(discover = false) {
      const open = () => openProfile(() => { throw Error('Unexpected conflict') }, discover)
      let p = await open()
      if (p.pending) p = await open()
      if (!p.remote?.active || 'remote' in p.connect || 'prove' in p.connect) throw Error('Missing or misplaced Remote proof')
      return p.remote
    }
    const prefix = new TextEncoder().encode('Bluefin linked screen personal passkey v5\0')
    const context = new Uint8Array(prefix.length + 97)
    context.set(prefix)
    crypto.getRandomValues(context.subarray(prefix.length + 1))
    const first = await enter()
    const proof = await first.prove(context)
    if (proof?.length !== 32) throw Error('Missing first proof')
    const same = bytes => bytes?.length === 32 && proof.every((v,i) => bytes[i] === v)
    const inFlight = first.prove(context)
    first.close()
    if (first.active || await inFlight || await first.prove(context)) throw Error('Retired key is still usable')
    localStorage.clear()
    const next = await enter(true)
    if (!same(await next.prove(context))) throw Error('Same passkey rejected with a fresh profile salt')
    for (const index of [prefix.length, prefix.length + 1, prefix.length + 33, prefix.length + 65]) {
      const alternate = context.slice()
      alternate[index] ^= 1
      const other = await next.prove(alternate)
      if (!other || same(other)) throw Error('Proof not bound to session and role')
    }
    for (const invalid of [context.slice(1), new Uint8Array(context.length), context.slice().fill(2,prefix.length,prefix.length+1)]) {
      if (await next.prove(invalid)) throw Error('Unexpected proof for malformed context')
    }
    next.close()
    localStorage.clear()
    const another = await enter()
    if (same(await another.prove(context))) throw Error('A different passkey matched')
    another.close()
    return true
  })
  assert(ok)
  console.log('Passkey PRF sign-in, fresh profile, role, pins, channel, retirement and credential isolation passed')
} finally {
  await browser.close()
}
