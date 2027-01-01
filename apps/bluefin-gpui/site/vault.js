// This origin has no relying-party server or user directory. Authentication
// means possession of a key that can open the local, authenticated ciphertext.
const ORIGINAL = 'bluefin.browser.v1'
// Preserve any incompatible preview data without accepting it for login
// or replacing it when the user creates a passkey profile.
const SEPARATE = 'bluefin.browser.passkey.v1'
function storeName() {
  const record = localStorage.getItem(ORIGINAL)
  return localStorage.getItem(SEPARATE) !== null || (record && JSON.parse(record).version === 2)
    ? SEPARATE : ORIGINAL
}
export const profileChanged = key => !key || key === ORIGINAL || key === SEPARATE
const encoder = new TextEncoder()
const random = size => crypto.getRandomValues(new Uint8Array(size))
const base64 = bytes => {
  let text = ''
  for (let i = 0; i < bytes.length; i += 8192) text += String.fromCharCode(...bytes.subarray(i, i + 8192))
  return btoa(text)
}
const decode = value => Uint8Array.from(atob(value), char => char.charCodeAt(0))
const url64 = bytes => base64(bytes).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '')
const preference = key => key.startsWith('bluefin.gpui.') ||
  key === 'bluefin.playback.jump-back-seconds' || key === 'bluefin.playback.jump-forward-seconds' ||
  ['bluefin.freeLibraries.v1', 'bluefin.freeTV.enabled', 'bluefin.publicLiveDirectory.v1'].includes(key)

// An authenticator can store the credential even if it only evaluates
// PRF on get(). Remember the public identifier across reloads so retry
// can never silently enroll another credential.
const PENDING = 'bluefin.enrollment.v1'
export function profileState() {
  const raw = localStorage.getItem(storeName())
  if (raw !== null) {
    parse(raw)
    return 'passkey'
  }
  const draft = readEnrollment()
  return draft ? draft.temporary ? 'temporary' : 'pending' : 'new'
}

function readEnrollment() {
  const record = JSON.parse(localStorage.getItem(PENDING))
  if (!record) return
  const id = decode(record.id)
  const salt = decode(record.salt)
  if (!id.length || id.length > 1023 || salt.length !== 32) throw Error('Invalid enrollment')
  return { ...record, id, salt }
}

function parse(raw) {
  const record = JSON.parse(raw)
  if (record?.version !== 1 || !record.id || record.id.length > 2048 ||
      decode(record.salt).length !== 32 || decode(record.iv).length !== 12 || !record.ciphertext) {
    throw Error('Invalid saved profile')
  }
  return record
}

async function derive(prf, salt, domain) {
  const ikm = await crypto.subtle.importKey('raw', prf, 'HKDF', false, ['deriveKey'])
  return crypto.subtle.deriveKey({
    name: 'HKDF', hash: 'SHA-256', salt,
    info: encoder.encode(domain)
  }, ikm, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt'])
}

const preferencesDomain = 'Bluefin browser preferences v1'
const recoveryDomain = 'Bluefin browser recovery v1'
const format = 'bluefin-recovery'
const fileLimit = 12 * 1024 * 1024
export async function readBackup(file) {
  if (!file.size || file.size > fileLimit) throw Error('Invalid backup size')
  const raw = await file.text()
  const record = parse(raw)
  if (record.format !== format || record.origin !== location.origin ||
      typeof record.id !== 'string' || !decode(record.id).length || decode(record.id).length > 1023 ||
      typeof record.ciphertext !== 'string' || record.salt.length !== 44 || record.iv.length !== 16)
    throw Error('Invalid recovery file')
  return record
}

// The first PRF input remains the random local salt. The second supplies
// a stable, origin-scoped return path even in an empty browser. The library
// only receives an independent listener seed, a verifier and ciphertext.
const returnContext = encoder.encode('bluefin/library-return/1 ' + location.origin)
// One user-verified sign-in supplies an origin-stable PRF output. Derive
// independent keys before clearing that buffer. A library can receive its
// return capability without ever seeing a Remote key or signing callback.
const remoteContext = encoder.encode('Bluefin linked screen personal passkey v5\0')
async function personalAuthorities(secret, id, response) {
  if (secret?.byteLength !== 32) return
  const auth = new Uint8Array(response.getAuthenticatorData?.() ?? response.authenticatorData)
  const rp = new Uint8Array(await crypto.subtle.digest('SHA-256', encoder.encode(location.hostname)))
  if (auth.length < 37 || (auth[32] & 5) !== 5 || !rp.every((v,i) => auth[i] === v)) return
  const material = await crypto.subtle.importKey('raw', secret, 'HKDF', false, ['deriveKey'])
  let key = await crypto.subtle.deriveKey({
    name: 'HKDF', hash: 'SHA-256',
    salt: encoder.encode(JSON.stringify([location.origin,id,'bluefin/remote/1'])),
    info: encoder.encode('Bluefin Remote session proof v1')
  }, material, {name:'HMAC', hash:'SHA-256', length:256}, false, ['sign'])
  const remote = Object.freeze({
    close() { key = undefined },
    get active() { return !!key },
    async prove(context) {
      if (!key || !(context instanceof Uint8Array) ||
          context.length !== remoteContext.length + 1 + 3 * 32 ||
          !remoteContext.every((v,i) => context[i] === v) ||
          context[remoteContext.length] > 1) return
      const proof = new Uint8Array(await crypto.subtle.sign('HMAC', key, context))
      if (key) return proof
      proof.fill(0)
    }
  })
  // A separate, nonextractable key. Never expose update authority via
  // library recovery, Remote or globalThis. Only a trusted host can ask
  // for an approval, with pins and release chosen from its local inventory.
  const updates = updateAuthority(material, id)
  return {remote, updates}
}

function updateAuthority(material, id) {
  const domain = encoder.encode('Bluefin Connect owner update v1\0')
  const pin = bytes => Array.isArray(bytes) && bytes.length === 32 && bytes.some(Boolean) &&
    Array.from(bytes).every(n => Number.isInteger(n) && n >= 0 && n <= 255)
  const same = (buf, offset, want) => want.every((v, i) => v === buf[offset+i])
  return Object.freeze({
    close() { material = undefined },
    async approve({sources, target, release, installed, expires}) {
      const now = Math.floor(Date.now() / 1000)
      if (!material || !pin(target) || !Array.isArray(sources) || sources.length < 1 || sources.length > 4 ||
          !Array.from(sources).every(p => pin(p) && !same(p, 0, target)) ||
          !Number.isSafeInteger(expires) || expires <= now || expires > now + 1800 ||
          !Number.isSafeInteger(installed) || installed < 1 || !release ||
          !Number.isSafeInteger(release.build) || release.build <= installed ||
          !Number.isSafeInteger(release.bytes) || release.bytes <= 0 || release.bytes > 512*1024*1024 ||
          !pin(release.sha256) || !['ios','tvos','macos','android','linux','windows','web','smart_tv','visionos','watchos','server'].includes(release.platform)) return
      const allowed = sources.map(p => Uint8Array.from(p))
      const receiver = Uint8Array.from(target)
      const {platform, build, bytes, sha256} = release
      const serialized = encoder.encode(JSON.stringify({platform, build, bytes, sha256: Array.from(sha256)}))
      let key = await crypto.subtle.deriveKey({
        name:'HKDF', hash:'SHA-256',
        salt:encoder.encode(JSON.stringify([location.origin,id,'bluefin/update/1'])),
        info:encoder.encode('Bluefin Connect owner update proof v1')
      }, material, {name:'HMAC', hash:'SHA-256', length:256}, false, ['sign'])
      if (!material) return
      const live = () => !!material && !!key && Date.now() < expires * 1000
      const offset = domain.length + 1
      let first, step = 0
      return Object.freeze({
        close() { key = undefined },
        async prove(context) {
          if (!live() || step > 3 || !(context instanceof Uint8Array) ||
              context.length !== offset + 96 + serialized.length) return
          const data = new Uint8Array(context)
          if (!same(data, 0, domain) || data[offset - 1] !== step ||
              !allowed.some(p => same(data, offset, p)) || !same(data, offset + 32, receiver) ||
              !same(data, offset + 96, serialized) || (first && !same(data, offset, first))) return
          if (!step) first = data.slice(offset, offset + 96)
          ++step
          const proof = new Uint8Array(await crypto.subtle.sign('HMAC', key, data))
          if (live()) return proof
          proof.fill(0)
        }
      })
    }
  })
}

async function libraryReturn(secret, id) {
  if (secret?.byteLength !== 32) return
  const bytes = new Uint8Array(secret)
  const context = encoder.encode(JSON.stringify([location.origin,id,'bluefin/library-return/1']))
  const material = await crypto.subtle.importKey('raw',bytes,'HKDF',false,['deriveBits','deriveKey'])
    .finally(()=>bytes.fill(0))
  const input = name => ({name:'HKDF',hash:'SHA-256',salt:context,info:encoder.encode(name)})
  const key = await crypto.subtle.deriveKey(input('session'),material,{name:'AES-GCM',length:256},false,['encrypt','decrypt'])
  return Object.freeze({
    async seeds() {
      return new Uint8Array(await crypto.subtle.deriveBits(input('listener and reader'),material,512))
    },
    async seal(value) {
      const iv = random(12)
      const plain = encoder.encode(value)
      try {
        const sealed = new Uint8Array(await crypto.subtle.encrypt({name:'AES-GCM',iv,additionalData:context},key,plain))
        return base64(new Uint8Array([...iv,...sealed]))
      } finally { plain.fill(0) }
    },
    async open(value) {
      if (typeof value !== 'string' || value.length > 16384) throw Error('Invalid sealed library')
      const data = decode(value)
      const clear = new Uint8Array(await crypto.subtle.decrypt({
        name:'AES-GCM',iv:data.subarray(0,12),additionalData:context
      },key,data.subarray(12)))
      try { return new TextDecoder('utf-8',{fatal:true}).decode(clear) }
      finally { clear.fill(0) }
    }
  })
}

// A saved passkey can still have the old random suffix in its account label.
// Only the authenticator's user handle identifies that account. A provider
// may omit it or ignore the signal. Never block unlocking on a label update.
function refreshPasskeyLabel(rpId, response) {
  const handle = response.userHandle
  if (!handle?.byteLength) return
  try {
    void PublicKeyCredential.signalCurrentUserDetails?.({
      rpId, userId: url64(new Uint8Array(handle)), name: 'Bluefin', displayName: 'Bluefin'
    })?.catch(() => {})
  } catch {}
}

function checkCredential(credential, challenge, creating, id) {
  if (!credential) throw new DOMException('No credential', 'NotAllowedError')
  const client = JSON.parse(new TextDecoder().decode(credential.response.clientDataJSON))
  const rawId = new Uint8Array(credential.rawId)
  if (client.origin !== location.origin || client.crossOrigin || client.challenge !== url64(challenge) ||
      client.type !== (creating ? 'webauthn.create' : 'webauthn.get') ||
      !rawId.length || rawId.length > 1023 || (id && base64(id) !== base64(rawId))) throw Error('Unexpected credential')
  return rawId
}

export async function openProfile(onConflict, discover = false, backup = null) {
  const STORE = storeName()
  const previous = localStorage.getItem(STORE)
  const saved = previous === null ? null : parse(previous)
  const enrolled = saved ? null : readEnrollment()
  if (backup && (saved || enrolled || discover)) throw Error('Cannot replace a profile')
  const draft = backup ? { id: decode(backup.id), salt: decode(backup.salt) } : discover ? null : enrolled
  const creating = !saved && !draft && !discover
  if (creating) {
    // Check that even a fresh profile can write before asking the OS to enroll.
    localStorage.setItem(PENDING + '.probe', '1')
    localStorage.removeItem(PENDING + '.probe')
  }
  const challenge = random(32)
  const rpId = location.hostname
  const salt = saved ? decode(saved.salt) : draft?.salt ?? random(32)
  const options = { challenge, timeout: 90000, extensions: { prf: { eval: { first: salt, second: returnContext } } } }
  const id = saved ? decode(saved.id) : draft?.id
  const credential = creating
    ? await navigator.credentials.create({ publicKey: {
        ...options, rp: { id: rpId, name: 'Bluefin' },
        user: { id: random(32), name: 'Bluefin', displayName: 'Bluefin' },
        pubKeyCredParams: [-7, -257].map(alg => ({ type: 'public-key', alg })),
        authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
        attestation: 'none'
      } })
    : await navigator.credentials.get({ publicKey: {
        ...options, rpId, allowCredentials: id ? [{ type: 'public-key', id }] : [], userVerification: 'required'
      } })
  const rawId = checkCredential(credential, challenge, creating, id)
  const header = { version: 1, id: base64(rawId), salt: base64(salt) }
  if (creating && localStorage.getItem(STORE) === null) {
    const key = credential.response.getPublicKey?.()
    const alg = credential.response.getPublicKeyAlgorithm?.()
    const signer = key && [-7,-257].includes(alg) ? {spki:base64(new Uint8Array(key)), alg} : {}
    localStorage.setItem(PENDING, JSON.stringify({...header,...signer}))
  }
  const result = credential.getClientExtensionResults().prf
  const secret = result?.results?.first
  if (secret?.byteLength !== 32) {
    if (creating) return { pending: true }
    if (!saved && enrolled?.spki && header.id === base64(enrolled.id) &&
        await verifySession(credential.response, enrolled) && localStorage.getItem(STORE) === null) {
      localStorage.setItem(PENDING, JSON.stringify({...header, spki:enrolled.spki, alg:enrolled.alg, temporary:true}))
      refreshPasskeyLabel(rpId, credential.response)
      return temporaryProfile()
    }
    throw new DOMException('This credential did not return a profile key.', 'NotSupportedError')
  }
  const bytes = new Uint8Array(secret)
  const [key, deviceKey, libraryKey, mediaKey, restoreKey] = await Promise.all([
    preferencesDomain, 'Bluefin peer identity v1', 'Bluefin library grants v1',
    'Bluefin local media v1', ...(backup ? [recoveryDomain] : [])
  ].map(domain => derive(bytes, salt, domain))).finally(() => bytes.fill(0))
  const envelope = { format, version: 1, origin: location.origin, id: header.id, salt: header.salt }
  const context = encoder.encode(JSON.stringify(envelope))
  if (backup) header.space = url64(random(32))
  if (saved?.space !== undefined) {
    if (!/^[A-Za-z0-9_-]{43}$/.test(saved.space)) throw Error('Invalid profile namespace')
    header.space = saved.space
  }
  const stable = result.results.second
  const {remote, updates} = await personalAuthorities(stable, header.id, credential.response).catch(() => undefined) ?? {}
  const rejoin = await libraryReturn(stable, header.id)
  const connect = Object.freeze({passkeyProfile:true, namespace: header.space ?? url64(salt), deviceKey, libraryKey, rejoin, mediaKey})
  const additionalData = encoder.encode(JSON.stringify([location.origin, header]))
  let last = previous
  const values = new Map()
  let records
  if (saved || backup) {
    const source = saved || backup
    const clear = new Uint8Array(await crypto.subtle.decrypt({
      name: 'AES-GCM', iv: decode(source.iv), additionalData: backup ? context : additionalData
    }, backup ? restoreKey : key, decode(source.ciphertext)))
    let data
    try { data = JSON.parse(new TextDecoder().decode(clear)) } finally { clear.fill(0) }
    if (backup) records = data.records
    for (const [k, v] of backup ? data.preferences : data) {
      if (!preference(k) || typeof v !== 'string') throw Error('Invalid saved preference')
      values.set(k, v)
    }
  }
  // Previously paired profiles can still be missing their first library.
  // Signing out clears rememberLinks, so it never opts a profile back in.
  if (rejoin && ((discover && !saved) || values.get('bluefin.gpui.rememberLinks') === 'true')) {
    values.set('bluefin.gpui.findLibrary','true')
  }
  // Serialize updates across tabs. A stale tab must never overwrite newer
  // settings or silently replace a profile after storage was cleared.
  async function persist() {
    const iv = random(12)
    const body = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData },
      key, encoder.encode(JSON.stringify([...values])))
    const next = JSON.stringify({ ...header, iv: base64(iv), ciphertext: base64(new Uint8Array(body)) })
    await navigator.locks.request(STORE, () => {
      if (storeName() !== STORE || localStorage.getItem(STORE) !== last || (backup && !last && readEnrollment())) throw Error('Profile changed')
      localStorage.setItem(STORE, next)
      last = next
    })
  }
  if (backup) {
    const recovery = await import('./recovery.js')
    try {
      await recovery.stage(connect, records)
      await persist()
    } catch (e) {
      recovery.discard(connect)
      throw e
    }
    records = backup = null
  } else if (!saved) await persist()
  if (!creating) refreshPasskeyLabel(rpId, credential.response)
  localStorage.removeItem(PENDING)
  const queue = queuedPreferences(values, persist, onConflict)
  const backupRequests = new AbortController()
  async function saveProfile() {
    const {signal} = backupRequests
    signal.throwIfAborted()
    // Prompt only on explicit export. A previous unlock cannot authorize a backup.
    const challenge = random(32)
    const assertion = await navigator.credentials.get({ signal, publicKey: {
      challenge, rpId, timeout: 90000, userVerification: 'required',
      allowCredentials: [{ type: 'public-key', id: rawId }],
      extensions: { prf: { eval: { first: salt } } }
    } })
    checkCredential(assertion, challenge, false, rawId)
    if (!await verifiedUser(new Uint8Array(assertion.response.authenticatorData))) throw Error('Verification required')
    await queue.flush()
    const before = last
    function current() {
      signal.throwIfAborted()
      if (queue.failed() || before !== last || storeName() !== STORE || localStorage.getItem(STORE) !== last)
        throw Error('Profile changed')
    }
    current()
    // Authenticate the saved profile with the fresh PRF before reading either journal.
    const profile = parse(before)
    const secret = new Uint8Array(assertion.getClientExtensionResults().prf?.results?.first)
    let recoveryKey
    try {
      if (secret.length !== 32) throw Error('Profile key unavailable')
      const preferencesKey = await derive(secret, salt, preferencesDomain)
      const clear = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: decode(profile.iv), additionalData },
        preferencesKey, decode(profile.ciphertext))
      new Uint8Array(clear).fill(0)
      recoveryKey = await derive(secret, salt, recoveryDomain)
    } finally { secret.fill(0) }
    const {snapshot} = await import('./recovery.js')
    current()
    const records = await snapshot(connect)
    current()
    const iv = random(12)
    const data = encoder.encode(JSON.stringify({preferences: [...values], records}))
    try {
      const body = await crypto.subtle.encrypt({name: 'AES-GCM', iv, additionalData: context}, recoveryKey, data)
      current()
      const file = new Blob([JSON.stringify({...envelope, iv: base64(iv), ciphertext: base64(new Uint8Array(body))})],
        {type: 'application/octet-stream'})
      if (file.size > fileLimit) throw Error('Profile too large')
      return file
    } finally { data.fill(0) }
  }
  return { preferences:queue.preferences, connect, remote, updates, saveProfile, flush:queue.flush,
    closeRecovery:() => backupRequests.abort() }
}

function queuedPreferences(values, persist, onConflict) {
  let pending = Promise.resolve()
  let failed = false
  const preferences = Object.freeze({
    getItem(k) { return values.get(k) ?? null },
    setItem(k, v) {
      if (failed || !preference(k) || typeof v !== 'string') throw Error('Cannot save preference')
      if (values.get(k) === v) return
      values.set(k, v)
      pending = pending.then(() => failed ? undefined : persist()).catch(() => {
        failed = true
        onConflict()
      })
    }
  })
  return {preferences, flush:() => pending, failed:() => failed}
}

// ES256 assertions carry a DER SEQUENCE of two positive INTEGERs. Web Crypto
// verifies a pair of fixed-width P-256 coordinates. Reject non-canonical DER.
function es256(bytes) {
  if (bytes[0] !== 0x30 || bytes[1] !== bytes.length - 2 || bytes.length > 72) throw Error('Invalid signature')
  const raw = new Uint8Array(64)
  let at = 2
  for (const end of [32,64]) {
    if (bytes[at++] !== 2) throw Error('Invalid integer')
    const n = bytes[at++]
    if (!n || n > 33 || at + n > bytes.length || bytes[at] >= 128 ||
        (n > 1 && bytes[at] === 0 && bytes[at+1] < 128)) throw Error('Invalid length')
    const start = at + Number(bytes[at] === 0)
    at += n
    if (at - start > 32) throw Error('Invalid coordinate')
    raw.set(bytes.subarray(start,at),end - (at - start))
  }
  if (at !== bytes.length) throw Error('Trailing signature bytes')
  return raw
}

async function verifiedUser(auth) {
  if (auth.length < 37 || (auth[32] & 5) !== 5 || (auth[32] & 16 && !(auth[32] & 8))) return false
  const rp = new Uint8Array(await crypto.subtle.digest('SHA-256', encoder.encode(location.hostname)))
  return rp.every((b,i) => auth[i] === b)
}

// A non-PRF passkey may only authorize a fresh in-memory session. Verify
// the assertion against the public key captured at registration. A synced
// ID alone cannot authorize one, and it can never open a saved vault.
async function verifySession(response, enrolled) {
  const auth = new Uint8Array(response.authenticatorData)
  if (!await verifiedUser(auth)) return false
  const hash = async bytes => new Uint8Array(await crypto.subtle.digest('SHA-256',bytes))
  const data = new Uint8Array(auth.length + 32)
  data.set(auth)
  data.set(await hash(response.clientDataJSON),auth.length)
  const ec = enrolled.alg === -7
  if (!ec && enrolled.alg !== -257) return false
  const algorithm = ec ? {name:'ECDSA',namedCurve:'P-256'} : {name:'RSASSA-PKCS1-v1_5',hash:'SHA-256'}
  const key = await crypto.subtle.importKey('spki',decode(enrolled.spki),algorithm,false,['verify'])
  const signature = new Uint8Array(response.signature)
  return crypto.subtle.verify({name:algorithm.name,hash:'SHA-256'},key,ec ? es256(signature) : signature,data)
}

// This creates no account or authority. The existing Connect WASM owner
// creates its own installation and device keys only when the user pairs.
// No saved PRF, cached device, Remote proof or recovery export is inherited.
export function temporaryProfile() {
  const values = new Map()
  const preferences = Object.freeze({
    getItem(key) { return values.get(key) ?? null },
    setItem(key,value) {
      if (!preference(key) || typeof value !== 'string') throw Error('Invalid preference')
      values.set(key,value)
    }
  })
  return {temporary:true, preferences, connect:Object.freeze({temporary:true}), flush:async () => {}}
}

// A local wrapping key only. Connect still generates its own installation
// identity, journals the peer approval and resumes each library at its issuer.
// Any script running on this origin can use this key. It must never derive
// account, recovery, Remote, library-return or software update authority.
const installation = 'bluefin.restricted.v1'
export async function browserProfile(onConflict) {
  return navigator.locks.request(installation, async () => {
    const db = await new Promise((resolve, reject) => {
      const open = indexedDB.open(installation, 1)
      let blocked = false
      open.onupgradeneeded = () => open.result.createObjectStore('local')
      open.onblocked = () => { blocked = true; reject(Error('Close other Bluefin tabs')) }
      open.onerror = () => reject(open.error)
      open.onsuccess = () => blocked ? open.result.close() : resolve(open.result)
    })
    try {
      const saved = await new Promise((resolve, reject) => {
        const tx = db.transaction('local')
        const read = tx.objectStore('local').get('installation')
        tx.oncomplete = () => resolve(read.result)
        tx.onabort = () => reject(tx.error)
      })
      if (saved === undefined) {
        const bytes = random(32)
        const key = await crypto.subtle.importKey('raw', bytes, 'HKDF', false, ['deriveKey'])
          .finally(() => bytes.fill(0))
        const record = {key, namespace:url64(random(32))}
        await new Promise((resolve, reject) => {
          const tx = db.transaction('local','readwrite')
          tx.objectStore('local').add(record,'installation')
          tx.oncomplete = resolve
          tx.onabort = () => reject(tx.error)
        })
        return restrictedProfile(record, onConflict)
      }
      return restrictedProfile(saved, onConflict)
    } finally { db.close() }
  })
}

async function restrictedProfile({key, namespace}, onConflict) {
  if (!(key instanceof CryptoKey) || key.extractable || key.algorithm.name !== 'HKDF' ||
      key.usages.join() !== 'deriveKey' || typeof namespace !== 'string' ||
      !/^[A-Za-z0-9_-]{43}$/.test(namespace)) throw Error('Invalid browser installation')
  const salt = encoder.encode(JSON.stringify([location.origin, installation, namespace]))
  const [deviceKey, libraryKey, mediaKey, settings] = await Promise.all(
    ['device','library','media','settings'].map(purpose => crypto.subtle.deriveKey({
      name:'HKDF', hash:'SHA-384', salt, info:encoder.encode(purpose)
    }, key, {name:'AES-GCM',length:256}, false, ['encrypt','decrypt'])))
  const connect = Object.freeze({restricted:true, namespace, deviceKey, libraryKey, mediaKey})
  const store = installation + '.' + namespace
  let last = localStorage.getItem(store)
  const values = new Map()
  if (last !== null) {
    const {iv, body} = JSON.parse(last)
    const clear = new Uint8Array(await crypto.subtle.decrypt({
      name:'AES-GCM', iv:decode(iv), additionalData:salt
    }, settings, decode(body)))
    try {
      for (const [k,v] of JSON.parse(new TextDecoder().decode(clear))) {
        if (!preference(k) || typeof v !== 'string') throw Error('Invalid preference')
        values.set(k,v)
      }
    } finally { clear.fill(0) }
  }
  async function persist() {
    const iv = random(12)
    const body = await crypto.subtle.encrypt({name:'AES-GCM',iv,additionalData:salt},
      settings, encoder.encode(JSON.stringify([...values])))
    const next = JSON.stringify({iv:base64(iv),body:base64(new Uint8Array(body))})
    await navigator.locks.request(store, () => {
      if (localStorage.getItem(store) !== last) throw Error('Installation changed')
      localStorage.setItem(store, next)
      last = next
    })
  }
  return {connect, ...queuedPreferences(values, persist, onConflict)}
}
