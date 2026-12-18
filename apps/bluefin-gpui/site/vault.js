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

export async function openProfile(onConflict, discover = false) {
  const STORE = storeName()
  const previous = localStorage.getItem(STORE)
  const saved = previous === null ? null : parse(previous)
  const enrolled = saved ? null : readEnrollment()
  const draft = discover ? null : enrolled
  const creating = !saved && !draft && !discover
  if (creating) {
    // Check that even a fresh profile can write before asking the OS to enroll.
    localStorage.setItem(PENDING + '.probe', '1')
    localStorage.removeItem(PENDING + '.probe')
  }
  const challenge = random(32)
  const rpId = location.hostname
  const salt = saved ? decode(saved.salt) : draft?.salt ?? random(32)
  const options = { challenge, timeout: 90000, extensions: { prf: { eval: { first: salt } } } }
  const id = saved ? decode(saved.id) : draft?.id
  const credential = creating
    ? await navigator.credentials.create({ publicKey: {
        ...options, rp: { id: rpId, name: 'bluefin' },
        user: { id: random(32), name: 'bluefin ' + url64(random(5)), displayName: 'bluefin' },
        pubKeyCredParams: [-7, -257].map(alg => ({ type: 'public-key', alg })),
        authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
        attestation: 'none'
      } })
    : await navigator.credentials.get({ publicKey: {
        ...options, rpId, allowCredentials: id ? [{ type: 'public-key', id }] : [], userVerification: 'required'
      } })
  if (!credential) throw new DOMException('No credential', 'NotAllowedError')
  const client = JSON.parse(new TextDecoder().decode(credential.response.clientDataJSON))
  const rawId = new Uint8Array(credential.rawId)
  if (client.origin !== location.origin || client.crossOrigin || client.challenge !== url64(challenge) ||
      client.type !== (creating ? 'webauthn.create' : 'webauthn.get') ||
      !rawId.length || rawId.length > 1023 || (id && base64(id) !== base64(rawId))) throw Error('Unexpected credential')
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
      return temporaryProfile()
    }
    throw new DOMException('This credential did not return a profile key.', 'NotSupportedError')
  }
  const bytes = new Uint8Array(secret)
  const [key, deviceKey, libraryKey] = await Promise.all([
    'Bluefin browser preferences v1', 'Bluefin peer identity v1', 'Bluefin library grants v1'
  ].map(domain => derive(bytes, salt, domain))).finally(() => bytes.fill(0))
  const additionalData = encoder.encode(JSON.stringify([location.origin, header]))
  let last = previous
  const values = new Map()
  if (saved) {
    const clear = await crypto.subtle.decrypt({
      name: 'AES-GCM', iv: decode(saved.iv), additionalData
    }, key, decode(saved.ciphertext))
    for (const [k, v] of JSON.parse(new TextDecoder().decode(clear))) {
      if (!preference(k) || typeof v !== 'string') throw Error('Invalid saved preference')
      values.set(k, v)
    }
  }
  // Serialize updates across tabs. A stale tab must never overwrite newer
  // settings or silently replace a profile after storage was cleared.
  async function persist() {
    const iv = random(12)
    const body = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData },
      key, encoder.encode(JSON.stringify([...values])))
    const next = JSON.stringify({ ...header, iv: base64(iv), ciphertext: base64(new Uint8Array(body)) })
    await navigator.locks.request(STORE, () => {
      if (storeName() !== STORE || localStorage.getItem(STORE) !== last) throw Error('Profile changed')
      localStorage.setItem(STORE, next)
      last = next
    })
  }
  if (!saved) await persist()
  localStorage.removeItem(PENDING)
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
  const connect = Object.freeze({ namespace: url64(salt), deviceKey, libraryKey })
  return { preferences, connect, flush: () => pending }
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

// A non-PRF passkey may only authorize a fresh in-memory session. Verify
// the assertion against the public key captured at registration. A synced
// ID alone cannot authorize one, and it can never open a saved vault.
async function verifySession(response, enrolled) {
  const auth = new Uint8Array(response.authenticatorData)
  if (auth.length < 37 || (auth[32] & 5) !== 5 || (auth[32] & 16 && !(auth[32] & 8))) return false
  const hash = async bytes => new Uint8Array(await crypto.subtle.digest('SHA-256',bytes))
  const rp = await hash(encoder.encode(location.hostname))
  if (!rp.every((b,i) => auth[i] === b)) return false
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

function temporaryProfile() {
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
