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
  const patch = manifest.patches.find(p => digest === p.base.digest || digest === p.base.raw)
  const source = digest === manifest.digest || digest === manifest.raw ? manifest : patch?.base
  if (!source) return
  const raw = digest === source.raw
  const size = raw ? source.unpacked : source.size
  const bytes = entry ? await receive(entry, size) : record.bytes
  if (await trusted(bytes, {size,digest})) return {bytes, raw, source, patch}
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
  const patch = hit.patch
  const data = await download(new URL(patch.parts.file+'.bin',file), patch, signal, progress, false)
  const base = hit.raw ? hit.bytes : await inflate(hit.bytes,hit.source.unpacked)
  const edits = await inflate(data,patch.unpacked)
  const bytes = applyUpdate(base,edits,manifest.unpacked)
  if (!await trusted(bytes,{size:manifest.unpacked,digest:manifest.raw})) throw Error('Incomplete update')
  return {bytes,raw:true}
}

// Must mirror delta.rs. This works on bytes only, before WebAssembly sees
// the result. A short read, malformed edit or digest mismatch falls back to
// the full verified download.
export function applyUpdate(base, edits, size) {
  const view = new DataView(edits.buffer,edits.byteOffset,edits.byteLength)
  const bytes = new Uint8Array(size)
  let pos = 0, end = 0
  const word = () => { const n = view.getUint32(pos,true); pos += 4; return n }
  while (end < size) {
    const start = word(), n = word(), count = word()
    if (n+count === 0 || start+n > base.length || end+n+count > size || pos+count > edits.length)
      throw Error('Invalid update span')
    bytes.set(base.subarray(start,start+n),end)
    bytes.set(edits.subarray(pos,pos+count),end+n)
    pos += count
    end += n+count
  }
  const table = pos
  pos += 65536*4
  const count = word(), stop = edits.length-count
  if (stop-pos < count) throw Error('Missing corrections')
  // Predict calls to renumbered functions of the same encoded width.
  for (let i = 0; i+3 < size; i++) {
    if (bytes[i] !== 16 || bytes[i+1] < 128) continue
    const wide = bytes[i+2] >= 128
    if (wide && bytes[i+3] >= 4) continue
    const id = (bytes[i+1]&127) + ((bytes[i+2]&127)<<7) + (wide ? bytes[i+3]<<14 : 0)
    const next = id + view.getInt32(table+4*id,true)
    bytes[i+1] = 128 | (next&127)
    bytes[i+2] = (next>>7) | (wide ? 128 : 0)
    if (wide) bytes[i+3] = next>>14
    i += wide ? 3 : 2
  }
  let offset = 0
  for (let k = stop; k < edits.length; k++) {
    let shift = 0, b
    do {
      if (pos >= stop || shift > 28) throw Error('Invalid correction')
      b = edits[pos++]
      offset += (b&127) * 2**shift
      shift += 7
    } while (b&128)
    if (offset >= size) throw Error('Invalid offset')
    bytes[offset++] += edits[k]
  }
  if (pos !== stop) throw Error('Unused corrections')
  return bytes
}

// Size comes from the build, never from the response. A slow, advancing
// transfer gets more time than a socket that stopped delivering data.
async function receive(response, size, progress, checkpoint) {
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
      checkpoint?.(data, used)
      progress?.(used, size, undefined, value.byteLength)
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

// Most visits need a single streaming GET. The static host may answer a
// Range request with the *entire* module. Checkpoint complete, verified
// public blocks and only use the smaller URLs to resume after interruption.
// One bounded set of slots is shared across builds; a stale or corrupt block
// cannot pass either the per-block hash or the final whole-file check.
const transferCache = 'bluefin-resume-v1'
const missingBlocks = new Set()
async function download(url, meta, signal, progress, reload) {
  const {parts:{blockSize, file:base, hashes}, size} = meta
  if (meta.base) progress(0,size)
  const slot = i => new URL('/.bluefin/download/' + i,file).href
  const block = i => ({digest:hashes[i],size:Math.min(blockSize,size-i*blockSize)})
  let cache
  try { cache = await timed(caches.open(transferCache),600) } catch {}
  const save = async (i,bytes) => {
    if (cache && await trusted(bytes,block(i))) {
      await cache.put(slot(i),new Response(bytes,{headers:{'X-Bluefin-Digest':hashes[i]}}))
    }
  }
  async function saved(i) {
    if (!cache) return
    const hit = await cache.match(slot(i))
    if (hit?.headers.get('X-Bluefin-Digest') !== hashes[i]) return
    const bytes = await receive(hit,block(i).size)
    if (await trusted(bytes,block(i))) return bytes
  }
  const request = path => timed(fetch(path,{
    credentials:'omit',mode:'same-origin',redirect:'error',signal,cache:reload?'reload':'default'
  }), 18000)
  const first = cache && !missingBlocks.has(meta.digest) && await timed(saved(0),750).catch(() => {})
  signal.throwIfAborted()
  let data
  if (first) {
    data = new Uint8Array(size)
    data.set(first)
    let index = 1, used = first.length
    progress(used,size)
    const resume = async () => {
      while (index < hashes.length) {
        const i = index++
        signal.throwIfAborted()
        let bytes = await timed(saved(i),750).catch(() => {})
        if (!bytes) {
          const response = await request(new URL(base+'.'+i+'.bin',file))
          // An older static mirror may have the whole asset only. Let
          // the retry use it instead of requesting the same bad block.
          if (!response.ok) missingBlocks.add(meta.digest)
          bytes = await receive(response,block(i).size,(_, __, ___, delta) => {
            progress(used,size,undefined,delta)
          })
          if (!await trusted(bytes,block(i))) {
            missingBlocks.add(meta.digest)
            throw Error('Damaged download block')
          }
          void save(i,bytes).catch(() => {})
        }
        data.set(bytes,i*blockSize)
        progress(used+=bytes.length,size)
      }
    }
    await Promise.all([resume(),resume()])
  } else {
    let index = 0
    const checkpoint = cache && ((bytes,used) => {
      while (index < hashes.length && used >= Math.min((index+1)*blockSize,size)) {
        const i = index++
        // Copy only the completed block. Never persist a partial response
        // as the working player, or save a final block before verification.
        if (i+1 < hashes.length) void save(i,bytes.slice(i*blockSize,(i+1)*blockSize)).catch(() => {})
      }
    })
    try {
      data = await receive(await request(url),size,progress,checkpoint)
    } catch (error) {
      // Interrupted patch downloads can also resume. Invalid deltas
      // and unavailable storage still fall back to the full player.
      if (meta.base && !reload && index && !signal.aborted &&
          await timed(saved(0),750).catch(() => {})) {
        return download(url,meta,signal,progress,true)
      }
      throw error
    }
  }
  if (!await timed(trusted(data,meta),5000)) throw Error('Invalid binary')
  if (cache) void Promise.all(hashes.map((_,i)=>cache.delete(slot(i)))).catch(()=>{})
  return data
}

// Static hosting serves the compressed bytes as an opaque file. Pick the
// supported representation before fetching, so a cold start needs one GET.
// Bound the input as well as the output (receive) without a second file buffer.
function brotliStream(size) {
  const decoder = new DecompressionStream('brotli')
  let remaining = size
  const limit = new TransformStream({
    transform(chunk, controller) {
      remaining -= chunk.byteLength
      if (remaining < 0) throw Error('Oversized Brotli file')
      controller.enqueue(chunk)
    },
    flush() {
      if (remaining !== 0) throw Error('Incomplete Brotli file')
    }
  })
  return body => new Response(body.pipeThrough(limit).pipeThrough(decoder))
}

function readPlayer(manifest) {
  // Storage is optional. A broken cache must never prevent a network start.
  return timed(cached(manifest), 2500).catch(() => null)
}

async function binary(manifest, signal, progress, retry, local) {
  const hit = await (local ?? readPlayer(manifest))
  signal.throwIfAborted()
  if (hit?.source === manifest) return hit
  if (hit && !retry) {
    try {
      const updated = await upgrade(hit,manifest,signal,progress)
      signal.throwIfAborted()
      void remember(updated.bytes,manifest.raw).catch(() => {})
      return updated
    } catch {} // Missing, interrupted or invalid delta. Fetch a verified full copy.
  }
  // Preserve recovery of an interrupted gzip download before choosing a new
  // representation. A saved block still has to match the current release.
  let resume = false
  if (manifest.encoded) {
    try {
      const cache = await timed(caches.open(transferCache),600)
      const entry = await timed(cache.match(new URL('/.bluefin/download/0',file).href),750)
      if (entry?.headers.get('X-Bluefin-Digest') === manifest.parts.hashes[0]) {
        const size = Math.min(manifest.parts.blockSize,manifest.size)
        resume = await trusted(await receive(entry,size),{size,digest:manifest.parts.hashes[0]})
      }
    } catch {} // Optional storage cannot prevent a full download.
  }
  if (!retry && !resume && manifest.encoded?.file === 'bluefin.wasm.br.bin' &&
      manifest.encoded.size > 0 && manifest.encoded.size < manifest.size) {
    const request = new AbortController()
    const abort = () => request.abort()
    signal.addEventListener('abort',abort,{once:true})
    try {
      const decode = manifest.encoded.transport === 'static' ? brotliStream(manifest.encoded.size) : null
      const response = await timed(fetch(new URL(manifest.encoded.file,file), {
        credentials:'omit', mode:'same-origin', redirect:'error', signal:request.signal
      }),18000)
      // Older releases used HTTP content encoding and arrived decoded.
      // In both cases authenticate the exact module before compiling it.
      if (!response.ok || !response.body) throw Error('Missing player')
      if (!decode && response.headers.get('Content-Encoding') !== 'br') throw Error('Missing encoding')
      const bytes = await receive(decode ? decode(response.body) : response,manifest.unpacked,
        (used,total) => progress(used,total,undefined,0,true))
      if (!await trusted(bytes,{size:manifest.unpacked,digest:manifest.raw})) throw Error('Invalid module')
      signal.throwIfAborted()
      void remember(bytes,manifest.raw).catch(() => {})
      return {bytes,raw:true}
    } catch (error) {
      if (signal.aborted) throw error
    } finally {
      request.abort()
      signal.removeEventListener('abort',abort)
    }
  }
  for (let attempt = 0; attempt < 2; attempt++) {
    signal.throwIfAborted()
    const request = new AbortController()
    const abort = () => request.abort()
    signal.addEventListener('abort', abort, {once:true})
    try {
      progress(0, manifest.size, attempt)
      const bytes = await download(file,manifest,request.signal,progress,attempt || retry)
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

// This same, immutable module doubles as a short-lived compiler worker.
// No bindings, account state, network access or Wasm execution in the worker.
if (typeof DedicatedWorkerGlobalScope !== 'undefined' && self instanceof DedicatedWorkerGlobalScope) {
  self.onmessage = async ({data}) => {
    try { self.postMessage(await compile(data, data.size)) }
    catch { self.postMessage(null) }
  }
}

// Overlap a returning user's time on the sign-in screen with preparation
// of the verified local player. A miss (including an older release) waits
// for the gesture before requesting any player bytes or patches.
export async function warmPlayer(manifest) {
  const hit = await readPlayer(manifest)
  if (hit?.source !== manifest) return hit
  // Loading the glue does not instantiate Wasm. prepare joins this import.
  void import('./bluefin_gpui.js').catch(() => {})
  let worker
  try {
    worker = new Worker(import.meta.url, {type:'module', credentials:'omit'})
    const module = await timed(new Promise(resolve => {
      worker.onmessage = event => resolve(event.data)
      worker.onmessageerror = () => resolve(null)
      worker.onerror = event => { event.preventDefault(); resolve(null) }
      // Transfer ownership to avoid copying the full verified module.
      // A failed worker reopens and verifies the durable cache below.
      worker.postMessage({bytes:hit.bytes, raw:hit.raw, size:manifest.unpacked},[hit.bytes.buffer])
    }), 1500)
    if (module instanceof WebAssembly.Module) return {source:manifest, module}
  } catch {
    // Missing workers, timeouts and policy restrictions use the usual compiler.
  } finally { worker?.terminate() }
  return hit.bytes.byteLength ? hit : (await readPlayer(manifest)) ?? null
}

// Wait for the input bridge and drawing surface.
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
export function prepare(manifest, retry = false, local) {
  const session = new AbortController()
  let stage = 'download'
  let transfer, report
  // Count only network chunks. Restored blocks advance completion but
  // add no bytes to the rate. The existing status clock covers stalls.
  let received = 0, sampled = 0, at, last
  const rate = () => {
    const now = performance.now()
    if (at === undefined) return -1
    if (now - at >= 750 || (last === undefined && now - at >= 200)) {
      last = (received - sampled) * 1000 / (now - at)
      sampled = received
      at = now
    }
    return last ?? -1
  }
  const update = (bytes, total, attempt, delta = 0, decoded = false) => {
    at ??= performance.now()
    received += delta
    const percent = Math.floor(100 * bytes / total)
    if (transfer?.percent === percent && transfer.total === total && bytes) return
    transfer = {bytes, total, percent, attempt, decoded, rate:decoded ? () => -1 : rate}
    report?.(stage, transfer)
  }
  const bindings = timed(import('./bluefin_gpui.js'), 60000).catch(error => {
    stage = 'interface'
    throw error
  })
  // Each fetch and body read has an inactivity timeout. A progressing
  // transfer on a slow link must not be discarded at a fixed wall time.
  const player = binary(manifest, session.signal, update, retry, local).then(bytes => {
    session.signal.throwIfAborted()
    if (bytes.module) return bytes.module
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
