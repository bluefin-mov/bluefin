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

// Some browser sessions acknowledge Cache.put but lose the entry on
// navigation. Switch stores only after observing a miss after a write.
// Keep a single public binary, never a serialized module or profile.
let useDatabase = false
function playerRecord(record) {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open(cacheName, 1)
    open.onupgradeneeded = () => open.result.createObjectStore('binary')
    open.onerror = open.onblocked = () => reject(Error('Storage unavailable'))
    open.onsuccess = () => {
      const db = open.result
      try {
        const tx = db.transaction('binary', record ? 'readwrite' : 'readonly')
        const store = tx.objectStore('binary')
        const request = record ? store.put(record, 'current') : store.get('current')
        tx.oncomplete = () => resolve(request.result)
        tx.onabort = () => reject(Error('Storage interrupted'))
      } catch (error) { reject(error) }
      finally { db.close() }
    }
  })
}

async function cached(manifest) {
  let entry
  try { entry = await (await caches.open(cacheName)).match(cacheKey) } catch {}
  let record
  if (!entry) {
    if (!localStorage.getItem(cacheName)) return
    useDatabase = true
    record = await playerRecord()
    if (!(record?.bytes instanceof Uint8Array)) return
  }
  const digest = entry ? entry.headers.get('X-Bluefin-Digest') : record.digest
  const source = [manifest, manifest.delta?.base].find(m => m && (digest === m.digest || digest === m.raw))
  if (!source) return
  const raw = digest === source.raw
  const size = raw ? source.unpacked : source.size
  const bytes = entry ? await receive(entry, size) : record.bytes
  if (await trusted(bytes, {size,digest})) return {bytes, raw, source}
}

async function remember(bytes, digest) {
  if (!useDatabase) {
    try {
      const cache = await caches.open(cacheName)
      await cache.put(cacheKey, new Response(bytes, {
        headers: { 'X-Bluefin-Digest':digest, 'Content-Type':'application/octet-stream' }
      }))
    } catch { useDatabase = true }
  }
  if (useDatabase) await playerRecord({bytes, digest})
  try { localStorage.setItem(cacheName, '1') } catch {}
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
      signal.throwIfAborted()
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
      })), 1800)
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

// Only public code is prepared while the passkey prompt is up. Importing the
// bindings does not instantiate Wasm. The profile owner alone calls launch.
export function prepare(manifest, retry = false) {
  const session = new AbortController()
  let stage = 'download'
  let transfer, report
  const update = (bytes, total, attempt) => {
    const percent = Math.floor(100 * bytes / total)
    if (transfer?.percent === percent && transfer.total === total && bytes) return
    transfer = {bytes, total, percent, attempt}
    report?.(stage, transfer)
  }
  const bindings = timed(import('./bluefin_gpui.js'), 20000).catch(error => {
    stage = 'interface'
    throw error
  })
  const player = timed(binary(manifest, session.signal, update, retry), 120000).then(bytes => {
    session.signal.throwIfAborted()
    stage = 'compile'
    transfer = undefined
    report?.(stage)
    return compile(bytes, manifest.unpacked)
  })
  // A cancelled or slow ceremony may outlive either promise.
  const prepared = Promise.all([bindings, player]).catch(() => {
    session.abort()
    return null
  })
  return {
    cancel: () => session.abort(),
    async launch(onProgress) {
      report = onProgress
      report(stage, transfer)
      const result = await prepared
      report = undefined
      if (!result) return {ready:false, stage, reload:stage === 'interface'}
      onProgress('graphics')
      try {
        const [glue, module] = result
        await timed(glue.default({module_or_path:module}), 15000)
        await windowReady()
        return {ready:true}
      } catch {
        return {ready:false, stage:'graphics', reload:true}
      }
    }
  }
}
