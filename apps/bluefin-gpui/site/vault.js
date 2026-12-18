// This origin has no relying-party server or user directory. Authentication
// means possession of a key that can open the local, authenticated ciphertext.
const STORE = 'bluefin.browser.v1'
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
  const raw = localStorage.getItem(STORE)
  if (raw !== null) return parse(raw).version === 2 ? 'phrase' : 'passkey'
  return localStorage.getItem(PENDING) === null ? 'new' : 'pending'
}

function pending() {
  const record = JSON.parse(localStorage.getItem(PENDING))
  if (!record) return
  const id = decode(record.id)
  const salt = decode(record.salt)
  if (!id.length || id.length > 1023 || salt.length !== 32) throw Error('Invalid enrollment')
  return { id, salt }
}

function parse(raw) {
  const record = JSON.parse(raw)
  if (!(record?.version === 1 && record.id && record.id.length <= 2048 ||
        record?.version === 2 && record.kdf === 'PBKDF2-SHA256-600000') ||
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
  const previous = localStorage.getItem(STORE)
  const saved = previous === null ? null : parse(previous)
  if (saved && saved.version !== 1) throw Error('Passphrase required')
  const draft = saved || discover ? null : pending()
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
      !rawId.length || (id && base64(id) !== base64(rawId))) throw Error('Unexpected credential')
  const header = { version: 1, id: base64(rawId), salt: base64(salt) }
  if (creating && localStorage.getItem(STORE) === null) {
    localStorage.setItem(PENDING, JSON.stringify(header))
  }
  const result = credential.getClientExtensionResults().prf
  const secret = result?.results?.first
  if (secret?.byteLength !== 32) {
    if (creating) return { pending: true }
    throw new DOMException('This credential did not return a profile key.', 'NotSupportedError')
  }
  return unlock(previous, saved, header, new Uint8Array(secret), salt, onConflict)
}

// An explicit alternative for a new local profile. Never derive key material
// from a public credential ID, a signature or an unverified login assertion.
export async function openWithPhrase(phrase, creating, onConflict) {
  const previous = localStorage.getItem(STORE)
  const saved = previous === null ? null : parse(previous)
  if ((saved && saved.version !== 2) || creating !== !saved ||
      typeof phrase !== 'string' || phrase.length < 16 || phrase.length > 512) {
    throw Error('Invalid profile or passphrase')
  }
  const salt = saved ? decode(saved.salt) : random(32)
  const header = { version: 2, kdf: 'PBKDF2-SHA256-600000', salt: base64(salt) }
  const bytes = encoder.encode(phrase)
  const key = await crypto.subtle.importKey('raw', bytes, 'PBKDF2', false, ['deriveBits'])
  bytes.fill(0)
  const secret = await crypto.subtle.deriveBits({
    name: 'PBKDF2', hash: 'SHA-256', salt, iterations: 600000
  }, key, 256)
  return unlock(previous, saved, header, new Uint8Array(secret), salt, onConflict)
}

async function unlock(previous, saved, header, secret, salt, onConflict) {
  const [key, deviceKey, libraryKey] = await Promise.all([
    'Bluefin browser preferences v1', 'Bluefin peer identity v1', 'Bluefin library grants v1'
  ].map(domain => derive(secret, salt, domain))).finally(() => secret.fill(0))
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
      if (localStorage.getItem(STORE) !== last) throw Error('Profile changed')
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
