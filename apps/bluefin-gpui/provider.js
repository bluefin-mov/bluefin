// Only Rust's audited catalog constructors choose the URL and maximum size.
export async function providerBytes(url, limit, signal) {
  const target = new URL(url)
  if (target.protocol !== 'https:' || target.username || target.password ||
      target.origin === location.origin || !Number.isSafeInteger(limit) || limit < 1 || limit > 12 * 1024 * 1024) {
    throw Error('Invalid provider request')
  }
  const response = await fetch(target, {
    credentials: 'omit', referrerPolicy: 'no-referrer', mode: 'cors',
    redirect: 'error', signal: AbortSignal.any([signal, AbortSignal.timeout(15000)])
  })
  if (!response.ok || !response.body || Number(response.headers.get('content-length')) > limit) {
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
