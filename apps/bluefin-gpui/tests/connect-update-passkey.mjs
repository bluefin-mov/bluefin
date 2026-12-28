// Real CTAP2 PRF + two local Connect processes. Disposable identities only.
// Supply the update-host executable and device-public-identity example paths.
import { strict as assert } from 'node:assert'
import { randomBytes } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { resolve, join } from 'node:path'
import { runApprovedUpdate } from '../../../tools/connect-update-host.mjs'

const tool = resolve(process.argv[2]), inspect = resolve(process.argv[3])
const origin = 'https://bluefin.example.org'
const vault = readFileSync(new URL('../site/vault.js',import.meta.url))
const browser = await createRequire(import.meta.url)('playwright').chromium.launch()
const dir = mkdtempSync(join(tmpdir(), 'bluefin-update-'))
function peer(name) {
  const seed = randomBytes(32), path = join(dir, name)
  writeFileSync(path, seed, {mode:0o600})
  const {endpoint_id,server_certificate_sha256} = JSON.parse(execFileSync(inspect,[path]))
  return {seed:[...seed], pin:{endpoint_id,certificate_sha256:server_certificate_sha256}}
}
try {
  const source = join(dir, 'input.test'), dest = join(dir,'received.test')
  const data = randomBytes(131073)
  writeFileSync(source, data)
  const release = JSON.parse(execFileSync(tool,['describe','ios','14',source]))
  const a = peer('host'), b = peer('receiver')
  const expires = Math.floor(Date.now()/1000) + 60
  const signingKey = randomBytes(32)
  const sign = (...args) => JSON.parse(execFileSync(tool,args,{input:signingKey}))
  const publisher_pin = sign('publisher-pin')
  const manifest = sign('sign','ios','14',String(expires + 30),source)
  signingKey.fill(0)
  assert.deepEqual(manifest.release,release)
  const intent = {sources:[a.pin.endpoint_id],target:b.pin.endpoint_id,release,installed:13,expires}
  const page = await browser.newPage()
  const session = await page.context().newCDPSession(page)
  await session.send('WebAuthn.enable')
  await session.send('WebAuthn.addVirtualAuthenticator', {options: {
    protocol:'ctap2', ctap2Version:'ctap2_1', transport:'internal', hasResidentKey:true,
    hasUserVerification:true, isUserVerified:true, automaticPresenceSimulation:true, hasPrf:true, hasHmacSecret:true,
  }})
  await page.route('**/*', route => {
    const url = route.request().url()
    if (url === origin + '/') return route.fulfill({body:'<!doctype html><title>Updates</title>',contentType:'text/html'})
    if (url === origin + '/vault.js') return route.fulfill({body:vault,contentType:'text/javascript'})
    return route.abort()
  })
  await page.goto(origin)
  await page.evaluate(async intent => {
    const {openProfile} = await import('/vault.js')
    async function signIn(discover) {
      localStorage.clear()
      const open = () => openProfile(() => { throw Error('profile conflict') }, discover)
      let profile = await open()
      if (profile.pending) profile = await open()
      if (!profile.updates || 'updates' in profile.connect) throw Error('Missing or misplaced authority')
      return profile
    }
    const owner = await signIn(false)
    const same = await signIn(true)
    const friend = await signIn(false)
    globalThis.profiles = {owner, same, friend}
    for (const invalid of [{installed:14},{expires:0},{sources:[intent.target]},{target:[1]}]) {
      if (await owner.updates.approve({...intent,...invalid})) throw Error('Unapproved intent')
    }
    const handle = await owner.updates.approve(intent)
    const domain = new TextEncoder().encode('Bluefin Connect owner update v1\0')
    const context = Uint8Array.from([...domain,0,...intent.sources[0],...intent.target,
      ...crypto.getRandomValues(new Uint8Array(32)),...new TextEncoder().encode(JSON.stringify(intent.release))])
    for(const pos of [0,domain.length,domain.length+1,domain.length+33,context.length-1]) {
      const altered = context.slice()
      altered[pos] ^= 1
      if (await handle.prove(altered)) throw Error('Changed request signed')
    }
    if (await owner.remote.prove(context)) throw Error('Remote accepted update')
    if (!(await handle.prove(context)) || await handle.prove(context)) throw Error('Replay allowed')
    context[domain.length] = 1
    context[domain.length+65] ^= 1
    if (await handle.prove(context)) throw Error('Changed channel signed')
    context[domain.length+65] ^= 1
    const pending = handle.prove(context)
    handle.close()
    if (await pending) throw Error('Closed proof returned')
  },intent)

  function authority(user) {
    return {
      async approve(intent) {
        const ok = await page.evaluate(async ({intent,user}) => {
          const profile = globalThis.profiles[user]
          profile.handle = await profile.updates.approve(intent)
          return !!profile.handle
        },{intent,user})
        if (!ok) return
        return {
          async prove(context) {
            const proof = await page.evaluate(async ({user,ctx}) => {
              const proof = await globalThis.profiles[user].handle.prove(Uint8Array.from(ctx))
              return proof ? [...proof] : null
            },{user,ctx:[...context]})
            return proof && Uint8Array.from(proof)
          },
          close: () => page.evaluate(user => globalThis.profiles[user].handle.close(), user)
        }
      }
    }
  }
  function job(local, remote, route) {
    return {
      profile:{version:1, seed:local.seed, peers:[remote.pin],pending:null,issue:null,
        peer_routes:route ? [{peer:remote.pin,relay_urls:[],direct_addresses:route.direct_addresses}] : []},
      peer:remote.pin,bind:'127.0.0.1:0',allowed_relays:[],platform:'ios',
      installed:intent.installed,manifest,publisher_pin,expires
    }
  }

  for (const change of [{publisher_pin:Array(32).fill(1)}, {manifest:{...manifest, proof:[]}}]) {
    await assert.rejects(runApprovedUpdate({tool,mode:'stage',path:dest,
      job:{...job(b,a),...change},localPin:b.pin,authority:authority('same')}))
    assert(!existsSync(dest))
  }
  for (const user of ['friend','same']) {
    let ready
    const receipts = []
    const onReceipt = receipt => receipts.push(receipt)
    const announced = new Promise(resolve => { ready = resolve })
    const server = runApprovedUpdate({tool,mode:'offer',path:source,job:job(a,b),
      localPin:a.pin,authority:authority('owner'),onListening:ready,onReceipt})
    const route = await Promise.race([announced,server])
    const receiver = runApprovedUpdate({tool,mode:'stage',path:dest,job:job(b,a,route),
      localPin:b.pin,authority:authority(user),onReceipt})
    const [sent,got] = await Promise.allSettled([server,receiver])
    if (user === 'friend') {
      assert.equal(receipts.length,0)
      assert(sent.status === 'rejected' && got.status === 'rejected' && !existsSync(dest))
    } else {
      assert.equal(sent.value,'peer_verified_bytes')
      assert.equal(got.value,'staged')
      assert.deepEqual(readFileSync(dest),data)
      assert.deepEqual(receipts.map(r => r.state).sort(),['peer_verified_bytes','staged'])
      for (const {state,paths} of receipts) {
        assert.deepEqual(paths,{open:'direct_ip',commit:'direct_ip'})
        assert.notEqual(state,'installed')
      }
    }
  }
  console.log('Connect + virtual passkey verified. Same owner staged, other owner denied, replay, changed intent and retirement refused.')
} finally {
  await browser.close()
  rmSync(dir,{recursive:true,force:true})
}
