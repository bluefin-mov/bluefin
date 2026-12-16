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

export function profileExists() {
  return localStorage.getItem(STORE) !== null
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

export async function openProfile(draft, onConflict, discover = false) {
  const previous = localStorage.getItem(STORE)
  const saved = previous === null ? null : parse(previous)
  // Discover only when no local ciphertext exists. A different credential
  // must never replace an existing profile or become its decryption key.
  const creating = !saved && !draft && !discover
  const challenge = random(32)
  const rpId = location.hostname
  const salt = saved ? decode(saved.salt) : draft?.salt ?? random(32)
  const options = { challenge, timeout: 90000, extensions: { prf: { eval: { first: salt } } } }
  const id = saved ? decode(saved.id) : draft?.id
  const credential = creating
    ? await navigator.credentials.create({ publicKey: {
        ...options, rp: { id: rpId, name: 'Bluefin' },
        user: { id: random(32), name: 'Bluefin ' + url64(random(5)), displayName: 'Bluefin' },
        pubKeyCredParams: [-7, -257].map(alg => ({ type: 'public-key', alg })),
        authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
        attestation: 'none'
      } })
    : await navigator.credentials.get({ publicKey: {
        ...options, rpId, allowCredentials: id ? [{ type: 'public-key', id }] : [], userVerification: 'required'
      } })
  const client = JSON.parse(new TextDecoder().decode(credential.response.clientDataJSON))
  const rawId = new Uint8Array(credential.rawId)
  if (client.origin !== location.origin || client.crossOrigin || client.challenge !== url64(challenge) ||
      client.type !== (creating ? 'webauthn.create' : 'webauthn.get') ||
      !rawId.length || (id && base64(id) !== base64(rawId))) throw Error('Unexpected credential')
  const result = credential.getClientExtensionResults().prf
  if (creating && result?.enabled && !result.results?.first) return { draft: { id: rawId, salt } }
  if (result?.results?.first?.byteLength !== 32) {
    throw new DOMException('Please use a passkey provider that supports PRF encryption.', 'NotSupportedError')
  }
  // Domain-separated non-exportable keys. Each local profile has its own
  // random salt so another credential cannot open a previous installation.
  const [key, deviceKey, libraryKey] = await Promise.all([
    'Bluefin browser preferences v1', 'Bluefin peer identity v1', 'Bluefin library grants v1'
  ].map(domain => derive(result.results.first, salt, domain)))
  new Uint8Array(result.results.first).fill(0)
  const header = { version: 1, id: base64(rawId), salt: base64(salt) }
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
