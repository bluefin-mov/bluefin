// Only the public application binary goes into this cache. Profiles, media,
// launch fragments, invitations and session keys never pass through it.
const file = new URL('bluefin.wasm.bin', import.meta.url)
const cacheName = 'bluefin-player-v1'
const cacheKey = new URL('/.bluefin/player', import.meta.url).href

function timed(work, ms) {
  let timer
  return Promise.race([
    work,
    new Promise((_, reject) => { timer = setTimeout(() => reject(Error('Startup timed out')), ms) })
  ]).finally(() => clearTimeout(timer))
}

async function trusted(bytes, manifest) {
  if (bytes.byteLength !== manifest.size) return false
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))
  return 'sha256-' + btoa(String.fromCharCode(...hash)) === manifest.digest
}

async function cached(manifest) {
  const entry = await (await caches.open(cacheName)).match(cacheKey)
  if (!entry || entry.headers.get('X-Bluefin-Digest') !== manifest.digest) return
  const bytes = await receive(entry, manifest.size)
  if (await trusted(bytes, manifest)) return bytes
}

async function remember(bytes, manifest) {
  const cache = await caches.open(cacheName)
  await cache.put(cacheKey, new Response(bytes, {
    headers: { 'X-Bluefin-Digest':manifest.digest, 'Content-Type':'application/octet-stream' }
  }))
}

// Size comes from the build, never from the response. A slow, advancing
// transfer gets more time than a socket that stopped delivering data.
async function receive(response, size, progress) {
  if (!response.ok || !response.body) throw Error('Missing binary')
  const reader = response.body.getReader()
  const data = new Uint8Array(size)
  let used = 0
  try {
    for (;;) {
      const {done, value} = await timed(reader.read(), 12000)
      if (done) break
      if (used + value.byteLength > size) throw Error('Oversized binary')
      data.set(value, used)
      used += value.byteLength
      progress?.(used, size)
    }
    if (used !== size) throw Error('Incomplete binary')
    return data
  } catch (error) {
    reader.cancel().catch(() => {})
    throw error
  } finally {
    reader.releaseLock()
  }
}

async function binary(manifest, signal, progress, retry) {
  // Storage is optional. A broken cache must never prevent a network start.
  const hit = await timed(cached(manifest), 650).catch(() => null)
  if (hit) return hit
  for (let attempt = 0; attempt < 2; attempt++) {
    signal.throwIfAborted()
    const request = new AbortController()
    const abort = () => request.abort()
    signal.addEventListener('abort', abort, {once:true})
    try {
      progress(0, manifest.size, attempt)
      const response = await timed(fetch(file, {
        credentials:'omit', mode:'same-origin', redirect:'error',
        signal:request.signal, cache:attempt || retry ? 'reload' : 'default'
      }), 12000)
      const bytes = await receive(response, manifest.size, progress)
      if (!await timed(trusted(bytes, manifest), 5000)) throw Error('Invalid binary')
      void remember(bytes, manifest).catch(() => {})
      return bytes
    } catch (error) {
      abort()
      if (attempt || signal.aborted) throw error
    } finally {
      signal.removeEventListener('abort', abort)
    }
  }
}

// Compile before calling the generated bindings. Only a compiled, verified
// module can start GPUI and there can be only one window per document.
async function compile(bytes, size) {
  const decompress = () => new Response(bytes).body.pipeThrough(new DecompressionStream('gzip'))
  if (WebAssembly.compileStreaming) {
    try {
      return await timed(WebAssembly.compileStreaming(new Response(decompress(), {
        headers: { 'Content-Type':'application/wasm' }
      })), 8500)
    } catch {
      // A streaming implementation may reject or stall on a constructed
      // response. Give the byte API a fresh decoder and a bounded wait.
    }
  }
  const raw = await timed(receive(new Response(decompress()), size), 9000)
  return await timed(WebAssembly.compile(raw), 18000)
}

// Like GPUIWebHost on Apple, wait for the input bridge and drawing surface.
// A temporary canvas also exists on a failed graphics adapter request.
async function windowReady() {
  const ready = () => document.querySelector('body > canvas') && document.querySelector('textarea')
  if (ready()) return
  let done
  const loaded = new Promise(resolve => { done = resolve })
  const check = new MutationObserver(() => { if (ready()) done() })
  try {
    check.observe(document.body, {childList:true, subtree:true})
    await timed(loaded, 15000)
  } finally {
    check.disconnect()
  }
}

export async function launch(manifest, ui, retry) {
  const session = new AbortController()
  const step = (name, detail) => {
    session.signal.throwIfAborted()
    ui.stage(name, detail)
  }
  let stage = 'download'
  let initialized = false
  try {
    step('download', 'Checking this device…')
    const [bindings, bytes] = await Promise.all([
      timed(import('./bluefin_gpui.js'), 20000).catch(error => {
        stage = 'interface'
        throw error
      }),
      timed(binary(manifest, session.signal, (received, total, attempt) => {
        if (!session.signal.aborted) ui.progress(received, total, attempt)
      }, retry), 120000)
    ])
    stage = 'compile'
    step(stage, 'Preparing the player…')
    const module = await compile(bytes, manifest.unpacked)
    stage = 'graphics'
    step(stage, 'Starting graphics and controls…')
    initialized = true
    await timed(bindings.default({module_or_path:module}), 15000)
    await windowReady()
    return {ready:true}
  } catch {
    return {ready:false, stage, reload:initialized || stage === 'interface'}
  } finally {
    session.abort()
  }
}
