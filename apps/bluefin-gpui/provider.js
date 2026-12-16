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
