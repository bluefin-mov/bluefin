// A tab can switch between rounds even when HTTP caching is unavailable.
// At most five public records, each within the reader's byte limit. Never
// retain other media, requests, credentials or viewer-specific replies.
const rounds = new Map()

// Only Rust's audited catalog constructors choose the URL and maximum size.
export async function providerBytes(url, limit, signal, prefix = false) {
  const target = new URL(url)
  const edition = !prefix && location.origin === 'https://bluefin.mov' &&
    /^https:\/\/bluefin\.mov\/catalog\/(?:books\/[1-9][0-9]{0,4}|scores\/(?:pl|bl1|bl2|ffb1|del))$/.test(url)
  if (target.protocol !== 'https:' || target.username || target.password ||
      (!edition && target.origin === location.origin) || !Number.isSafeInteger(limit) || limit < 1 || limit > 12 * 1024 * 1024) {
    throw Error('Invalid provider request')
  }
  const scores = edition && target.pathname.startsWith('/catalog/scores/')
  if (scores) {
    signal.throwIfAborted()
    const saved = rounds.get(url)
    if (saved && saved.expires > Date.now() && saved.bytes.length <= limit) {
      return [saved.bytes.slice(), 'application/json']
    }
    rounds.delete(url)
  }
  const response = await fetch(target, {
    credentials: 'omit', referrerPolicy: 'no-referrer', mode: 'cors',
    redirect: 'error', headers: prefix ? { Range: 'bytes=0-' + (limit - 1) } : undefined,
    signal: AbortSignal.any([signal, AbortSignal.timeout(edition ? 30000 : 15000)])
  })
  if (!response.ok || !response.body || (!prefix && Number(response.headers.get('content-length')) > limit)) {
    await response.body?.cancel()
    throw Error('Provider unavailable')
  }
  const reader = response.body.getReader()
  const chunks = []
  let size = 0
  try {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      // Some live edges ignore Range. Cancel the body as soon as the
      // requested prefix arrives instead of downloading a full segment.
      if (prefix && value.length >= limit - size) {
        chunks.push(value.subarray(0, limit - size))
        size = limit
        break
      }
      size += value.length
      if (size > limit) throw Error('Provider response too large')
      chunks.push(value)
    }
  } finally {
    await reader.cancel()
  }
  const data = new Uint8Array(size)
  let offset = 0
  for (const chunk of chunks) {
    data.set(chunk, offset)
    offset += chunk.length
  }
  const mime = (response.headers.get('content-type') || '').split(';')[0].trim().toLowerCase()
  if (scores && mime === 'application/json' && size <= 192 * 1024) {
    const max = /^public, max-age=(\d+)$/.exec(response.headers.get('cache-control'))?.[1]
    const date = Date.parse(response.headers.get('date'))
    const age = Math.max(0, Number(response.headers.get('age')), (Date.now() - date) / 1000)
    const left = Math.min(21600, Number(max)) - age
    if (left > 0) rounds.set(url, {bytes: data.slice(), expires: Date.now() + left * 1000})
  }
  return [data, mime]
}

export function jpegText(bytes) {
  let value = ''
  for (let offset = 0; offset < bytes.length; offset += 8192) {
    value += String.fromCharCode(...bytes.subarray(offset, offset + 8192))
  }
  return btoa(value)
}

// The browser owns the file handle and backpressure. The destination, grant
// and media identity are checked in Rust before the picker is shown.
export function canSaveMedia() {
  return window.top === window && (window.bluefinLocalDownloads?.enabled() || typeof window.showSaveFilePicker === 'function')
}
export async function saveMedia(url, authorization, suggestedName) {
  try {
    const target = new URL(url)
    if (target.protocol !== 'https:' || target.username || target.password ||
        target.hash || (authorization && (target.search ||
        !/\/Items\/[0-9a-f-]{36}\/Download$/.test(target.pathname)))) throw Error()
    const mesh = authorization.startsWith('bluefin-mesh-v1:')
    if (mesh && !/^bluefin-mesh-v1:[a-f0-9]{64}$/.test(authorization)) throw Error()
    const local = window.bluefinLocalDownloads?.enabled()
    const plan = local ? window.bluefinLocalDownloads.plan?.() : undefined
    const file = local ? null : await window.showSaveFilePicker({ suggestedName })
    // A mesh handle must never enter the browser's HTTP stack.
    const response = mesh ? await window.bluefinMeshDownload(authorization, target.href) : await fetch(target, {
      credentials: 'omit', redirect: 'error', cache: 'no-store', referrerPolicy: 'no-referrer',
      headers: authorization ? { Authorization: authorization } : {}
    })
    if (response.status !== 200 || !response.body ||
        /(?:html|json|xml)/i.test(response.headers.get('content-type') || '')) {
      await response.body?.cancel()
      throw Error()
    }
    if (local) return await window.bluefinLocalDownloads.save(response, suggestedName, plan)
    let stream
    try { stream = await file.createWritable() }
    catch (error) { await response.body.cancel(); throw error }
    await response.body.pipeTo(stream)
  } catch (error) {
    if (error?.name !== 'AbortError') window.alert('Couldn’t save this file. Check access and try again.')
  }
}

// A coarse suggestion only. Never shared between visitors or saved to a profile.
let pendingMarket
export async function marketHint() {
  if (location.origin !== 'https://bluefin.mov') throw Error()
  if (pendingMarket) return pendingMarket
  pendingMarket = marketOnce().finally(() => { pendingMarket = undefined })
  return pendingMarket
}
async function marketOnce() {
  const key = 'bluefin-market-hint-v1'
  try {
    const [time, country] = JSON.parse(sessionStorage.getItem(key))
    const age = Date.now() - time
    if (age >= 0 && age < 30 * 60_000 && /^[A-Z]{2}$/.test(country)) return country
  } catch {}

  const r = await fetch('/catalog/country', { credentials: 'omit', mode: 'same-origin',
    referrerPolicy: 'no-referrer', redirect: 'error', cache: 'no-store', signal: AbortSignal.timeout(3000) })
  if (!r.ok || r.headers.get('content-type') !== 'application/octet-stream') throw Error()
  const code = await r.text()
  if (!/^[A-Z]{2}$/.test(code)) throw Error()
  try { sessionStorage.setItem(key, JSON.stringify([Date.now(), code])) } catch {}
  return code
}

// The reply is untrusted text. Only the Rust catalog parser inspects it.
// Never put a provider page in the DOM or follow instructions in the HTML.
export async function watchPage(path, signal) {
  if (location.origin !== 'https://bluefin.mov' || !/^\/catalog\/(?:watch\/(?:movie|tv)\/[1-9]\d{0,9}\/[A-Z]{2}|art\/(?:movie|tv)\/[1-9]\d{0,9})$/.test(path)) throw Error()
  const r = await fetch(path, { credentials: 'omit', mode: 'same-origin', redirect: 'error',
    referrerPolicy: 'no-referrer', signal: AbortSignal.any([signal, AbortSignal.timeout(11000)]) })
  const url = r.headers.get('x-bluefin-page')
  if (!r.ok || !url || r.headers.get('content-type') !== 'application/octet-stream' || !r.body) throw Error()
  const reader = r.body.getReader(), parts = []
  let size = 0
  try {
    for (;;) {
      const {value, done} = await reader.read()
      if (done) break
      size += value.byteLength
      if (size > 2500000) throw Error()
      parts.push(value)
    }
  } finally { await reader.cancel() }
  return [url, await new Blob(parts).text()]
}
