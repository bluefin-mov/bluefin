// Anonymous cross-origin transport. A null reply is a miss, a string is a
// retry delay, and only bounded JSON bytes go to the Rust recording matcher.
export async function fetchLyrics(url, limit, controller) {
  if (!url.startsWith('https://lrclib.net/api/get?')) throw Error('Invalid lyric endpoint')
  const timer = setTimeout(() => controller.abort(), 12000)
  try {
    const response = await fetch(url, {
      credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'error',
      cache: 'no-store', signal: controller.signal,
      headers: { Accept: 'application/json', 'Lrclib-Client': 'Bluefin/0.1.0 (https://bluefin.mov)' }
    })
    if (response.status === 404) return null
    if (response.status === 429 || response.status === 503)
      return response.headers.get('Retry-After') || ''
    if (response.status !== 200 ||
        response.headers.get('Content-Type')?.split(';')[0].trim().toLowerCase() !== 'application/json' ||
        Number(response.headers.get('Content-Length')) > limit) throw Error('Invalid lyric response')
    const reader = response.body.getReader()
    const bytes = new Uint8Array(limit)
    let size = 0
    for (;;) {
      const { done, value } = await reader.read()
      if (done) return bytes.subarray(0, size)
      if (value.length > limit - size) throw Error('Oversized lyric response')
      bytes.set(value, size)
      size += value.length
    }
  } finally {
    clearTimeout(timer)
    controller.abort()
  }
}
