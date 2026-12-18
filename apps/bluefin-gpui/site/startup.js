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
  if (!entry) return
  const digest = entry.headers.get('X-Bluefin-Digest')
  const source = [manifest, manifest.delta?.base].find(m => m && (digest === m.digest || digest === m.raw))
  if (!source) return
  const raw = digest === source.raw
  const size = raw ? source.unpacked : source.size
  const bytes = await receive(entry, size)
  if (await trusted(bytes, {size,digest})) return {bytes, raw, source}
}

async function remember(bytes, digest) {
  const cache = await caches.open(cacheName)
  await cache.put(cacheKey, new Response(bytes, {
    headers: { 'X-Bluefin-Digest':digest, 'Content-Type':'application/octet-stream' }
  }))
}

function inflate(bytes, size) {
  return receive(new Response(new Response(bytes).body.pipeThrough(new DecompressionStream('gzip'))),size)
}

// Patch into a separate, bounded buffer. Never write partial data over the
// last working version. The resulting Wasm must match this release exactly.
async function upgrade(hit, manifest, signal, progress) {
  const patch = manifest.delta
  const response = await timed(fetch(new URL('update.bin',file), {
    credentials:'omit', mode:'same-origin', redirect:'error', signal
  }), 12000)
  const data = await receive(response,patch.size,progress)
  if (!await trusted(data,patch)) throw Error('Invalid update')
  const base = hit.raw ? hit.bytes : await inflate(hit.bytes,hit.source.unpacked)
  const edits = await inflate(data,patch.unpacked)
  const view = new DataView(edits.buffer)
  const bytes = new Uint8Array(manifest.unpacked)
  let pos = 0, end = 0
  const word = () => { const n = view.getUint32(pos,true); pos += 4; return n }
  while (pos < edits.length) {
    const size = word()
    bytes.set(edits.subarray(pos,pos+size),end)
    pos += size
    end += size
    const start = word(), count = word()
    if (start+count > base.length) throw Error('Invalid copy')
    bytes.set(base.subarray(start,start+count),end)
    end += count
  }
  if (end !== bytes.length || !await trusted(bytes,{size:end,digest:manifest.raw})) throw Error('Incomplete update')
  return {bytes,raw:true}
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
  const hit = await timed(cached(manifest), 2500).catch(() => null)
  if (hit?.source === manifest) return hit
  if (hit && !retry) {
    try {
      const updated = await upgrade(hit,manifest,signal,progress)
      signal.throwIfAborted()
      void remember(updated.bytes,manifest.raw).catch(() => {})
      return updated
    } catch {} // Missing, interrupted or invalid delta. Fetch a verified full copy.
  }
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
      void remember(bytes, manifest.digest).catch(() => {})
      return {bytes,raw:false}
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
async function compile({bytes,raw:unpacked}, size) {
  if (unpacked) return timed(WebAssembly.compile(bytes),18000)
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
