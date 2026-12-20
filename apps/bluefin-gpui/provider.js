// Only Rust's audited catalog constructors choose the URL and maximum size.
export async function providerBytes(url, limit, signal, prefix = false) {
  const target = new URL(url)
  const edition = !prefix && location.origin === 'https://bluefin.mov' &&
    /^https:\/\/bluefin\.mov\/catalog\/books\/[1-9][0-9]{0,4}(?:\/thumbnail)?$/.test(url)
  if (target.protocol !== 'https:' || target.username || target.password ||
      (!edition && target.origin === location.origin) || !Number.isSafeInteger(limit) || limit < 1 || limit > 12 * 1024 * 1024) {
    throw Error('Invalid provider request')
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
  return [data, (response.headers.get('content-type') || '').split(';')[0].trim().toLowerCase()]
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
  return window.top === window && typeof window.showSaveFilePicker === 'function'
}
export async function saveMedia(url, authorization, suggestedName) {
  try {
    const target = new URL(url)
    if (target.protocol !== 'https:' || target.username || target.password ||
        target.hash || (authorization && (target.search ||
        !/\/Items\/[0-9a-f-]{36}\/Download$/.test(target.pathname)))) throw Error()
    const file = await window.showSaveFilePicker({ suggestedName })
    const response = await fetch(target, {
      credentials: 'omit', redirect: 'error', cache: 'no-store', referrerPolicy: 'no-referrer',
      headers: authorization ? { Authorization: authorization } : {}
    })
    if (response.status !== 200 || !response.body ||
        /(?:html|json|xml)/i.test(response.headers.get('content-type') || '')) {
      await response.body?.cancel()
      throw Error()
    }
    let stream
    try { stream = await file.createWritable() }
    catch (error) { await response.body.cancel(); throw error }
    await response.body.pipeTo(stream)
  } catch (error) {
    if (error?.name !== 'AbortError') window.alert('Couldn’t save this file. Check access and try again.')
  }
}

export async function marketHint() {
  if (location.origin !== 'https://bluefin.mov') throw Error()
  const r = await fetch('/catalog/country', { credentials: 'omit', mode: 'same-origin',
    referrerPolicy: 'no-referrer', redirect: 'error', cache: 'no-store', signal: AbortSignal.timeout(3000) })
  if (!r.ok || r.headers.get('content-type') !== 'application/octet-stream') throw Error()
  const code = await r.text()
  if (!/^[A-Z]{2}$/.test(code)) throw Error()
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
