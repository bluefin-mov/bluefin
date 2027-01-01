import test from 'node:test'
import assert from 'node:assert/strict'

// Synthetic provider and empty journals. Exercise the real profile and backup format.
test('each backup needs a fresh verified profile passkey before reading journals', async () => {
  const store = new Map(), challenges = new Set()
  const id = crypto.getRandomValues(new Uint8Array(16))
  const secret = crypto.getRandomValues(new Uint8Array(32))
  const encode = s => new TextEncoder().encode(s)
  globalThis.location = new URL('https://client.example.org')
  Object.defineProperty(globalThis, 'localStorage', {value:{
    getItem:k => store.get(k) ?? null, setItem:(k,v) => store.set(k,v), removeItem:k => store.delete(k)
  }})
  let mode, requests = 0, reads = 0, salt
  const reply = async ({publicKey:p}) => {
    const type = p.rp ? 'webauthn.create' : 'webauthn.get'
    const challenge = Buffer.from(p.challenge).toString('base64url')
    assert(!challenges.has(challenge))
    challenges.add(challenge)
    if (p.rp) salt = p.extensions.prf.eval.first.slice()
    else {
      assert.deepEqual(p.extensions.prf.eval.first, salt)
      requests++
      assert.equal(p.userVerification,'required')
      assert.equal(p.rpId, location.hostname)
      assert.deepEqual(p.allowCredentials,[{type:'public-key', id}])
      if (mode === 'cancel') throw new DOMException('Cancelled','NotAllowedError')
    }
    const auth = new Uint8Array(37)
    auth.set(new Uint8Array(await crypto.subtle.digest('SHA-256',encode(location.hostname))))
    auth[32] = mode === 'no-uv' ? 1 : 5
    if (mode === 'wrong-rp') auth[0] ^= 1
    const client = {type,origin:location.origin,challenge}
    if (mode === 'stale') client.challenge = 'stale'
    const first = mode === 'wrong-key' ? new ArrayBuffer(32) : secret.slice().buffer
    return {rawId:mode === 'wrong-id' ? id.slice(1) : id,
      response:{authenticatorData:auth,clientDataJSON:encode(JSON.stringify(client))},
      getClientExtensionResults:() => mode === 'no-prf' ? {} : {prf:{results:{first}}}}
  }
  Object.defineProperty(globalThis, 'navigator', {value:{
    credentials:{create:reply,get:reply}, locks:{request:(_,run) => run()}
  }})
  globalThis.indexedDB = {deleteDatabase(){},open() {
    reads++
    const request = {result:{close(){},transaction(){
      const items = []
      const tx = {objectStore:() => ({get:() => { const item = {}; items.push(item); return item }})}
      queueMicrotask(() => { for (const item of items) item.onsuccess(); tx.oncomplete() })
      return tx
    }}}
    queueMicrotask(() => request.onsuccess())
    return request
  }}
  const {openProfile,readBackup} = await import('../site/vault.js')
  const profile = await openProfile(assert.fail)
  profile.preferences.setItem('bluefin.gpui.test','saved')
  await profile.flush()
  assert.equal(requests,0)
  const denials = {
    cancel:{name:'NotAllowedError'}, 'no-uv':/Verification required/, 'wrong-rp':/Verification required/,
    stale:/Unexpected credential/, 'wrong-id':/Unexpected credential/,
    'no-prf':/Profile key unavailable/, 'wrong-key':{name:'OperationError'}
  }
  for (mode of Object.keys(denials)) {
    await assert.rejects(profile.saveProfile(),denials[mode])
    assert.equal(reads,0)
  }
  mode = undefined
  const backup = await readBackup(await profile.saveProfile())
  await profile.saveProfile()
  assert.equal(requests,Object.keys(denials).length+2)
  const pending = profile.saveProfile()
  profile.closeRecovery()
  await assert.rejects(pending,{name:'AbortError'})
  await assert.rejects(profile.saveProfile(),{name:'AbortError'})
  store.clear()
  const restored = await openProfile(assert.fail,false,backup)
  assert.equal(restored.preferences.getItem('bluefin.gpui.test'),'saved')
  await readBackup(await restored.saveProfile())
  store.clear()
  await assert.rejects(restored.saveProfile(),/Profile changed/)
})
