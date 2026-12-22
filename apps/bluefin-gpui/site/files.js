// Only user-selected files and authorized downloads enter this private library.
const files = new Map()
const types = new Map(Object.entries({
  txt: 'text/plain', mp4: 'video/mp4', m4v: 'video/mp4', mov: 'video/quicktime', webm: 'video/webm',
  ogv: 'video/ogg', mp3: 'audio/mpeg', mpga: 'audio/mpeg', m4a: 'audio/mp4',
  m4b: 'audio/mp4', ogg: 'audio/ogg', oga: 'audio/ogg', opus: 'audio/ogg',
  wav: 'audio/wav', aac: 'audio/aac', flac: 'audio/flac'
}))

export function chooseFiles(x = 32, y = 32) {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.multiple = true
    input.accept = [...types.keys(), 'lrc', 'elrc'].map(ext => '.' + ext).join(',')
    // Safari animates its picker from the input's on-screen bounds. An
    // unattached input gives the system a zero-sized anchor in mid-screen.
    const canvas = document.querySelector?.('body > canvas')?.getBoundingClientRect()
    if (document.body) {
      input.tabIndex = -1
      input.setAttribute('aria-hidden', 'true')
      const left = Math.max(0, Math.min(innerWidth - 44, x + (canvas?.left ?? 0) - 22))
      const top = Math.max(0, Math.min(innerHeight - 44, y + (canvas?.top ?? 0) - 22))
      input.style.cssText = `position:fixed;left:${left}px;top:${top}px;width:44px;height:44px;opacity:0;pointer-events:none`
      document.body.append(input)
    }
    input.oncancel = () => { input.remove(); resolve('[]') }
    input.onchange = async () => {
      input.remove?.()
      const rows = []
      const player = document.createElement('video')
      // Only pair exact, unambiguous stems from this selection. A later
      // import from a different directory must never acquire an old sidecar.
      const songs = new Map(), sidecars = new Map()
      for (const file of input.files) {
        const ext = file.name.split('.').pop().toLowerCase()
        const stem = file.name.slice(0, -(ext.length + 1))
        if (ext === 'lrc' || ext === 'elrc') {
          if (stem && file.size && file.size <= 128 * 1024)
            sidecars.set(stem, sidecars.has(stem) ? null : file)
          continue
        }
        const mime = types.get(ext)
        if (!file.size || !mime || (ext === 'txt' ? file.size > bookLimit : !player.canPlayType(mime))) continue
        // Stable only for matching media. The vault gets an opaque key,
        // never a filename, a file handle or the sampled bytes.
        const id = crypto.randomUUID()
        let resumeKey = id
        try {
          const sample = new Blob([String(file.size), file.slice(0,4096), file.slice(-4096)])
          const hash = await crypto.subtle.digest('SHA-256', await sample.arrayBuffer())
          resumeKey = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2,'0')).join('')
        } catch { /* Keep the handle unique even if hashing is unavailable. */ }
        files.set(id, { file, mime })
        if (mime.startsWith('audio/') && ext !== 'm4b')
          songs.set(stem, songs.has(stem) ? null : id)
        const name = file.name.replace(/\.[^.]+$/, '').replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/g, '').trim()
        rows.push([id, name || 'Untitled', mime.startsWith('audio/'), ext === 'm4b', resumeKey, ext === 'txt'])
      }
      for (const [stem, id] of songs) {
        if (id && sidecars.get(stem)) files.get(id).sidecar = sidecars.get(stem)
      }
      if (!input.files.length) return resolve('[]')
      if (!rows.length) reject(Error('No supported media'))
      else {
        let failed = false
        for (const row of rows) {
          const entry = files.get(row[0])
          entry.row = row
          if (available() && setting('keepMedia') !== 'false') {
            try { await saveCopy(entry, entry.file.stream(), entry.file.size) }
            catch { failed = true }
          }
        }
        if (failed) window.alert('Some files are available only in this tab. Couldn’t save an encrypted copy. Check available space in Storage.')
        resolve(JSON.stringify(rows))
      }
    }
    try {
      // WebKit may cancel showPicker during a valid gesture.
      input.click()
    } catch (error) {
      input.remove?.()
      reject(error)
    }
  })
}

// The local lyric reader only gets the two user-selected blobs for this song.
export function lyricFiles(id) {
  const entry = files.get(id)
  if (!entry?.file || !entry.mime.startsWith('audio/')) return []
  return [entry.file, entry.sidecar]
}

export function openFile(id) {
  const entry = files.get(id)
  if (!entry) throw Error('Select the file again')
  if (!entry.file) {
    if (!navigator.serviceWorker?.controller || retired) throw Error('Reopen this tab to play saved files')
    const token = crypto.randomUUID()
    streams.set(token,entry)
    return location.origin + '/bluefin-media/local/' + token
  }
  // Force a media MIME type. Ignore the supplied extension's system association.
  const url = URL.createObjectURL(entry.file.slice(0, entry.file.size, entry.mime))
  globalThis.bluefinFileOpened?.(url, entry.file)
  return url
}

export function releaseFile(url) {
  if (url.includes('/bluefin-media/local/')) streams.delete(url.split('/').pop())
  if (url.startsWith('blob:')) {
    globalThis.bluefinFileClosed?.(url)
    URL.revokeObjectURL(url)
  }
}

// No camera permission or upload. Rust validates the decoded invitation and
// its expiry. Reading a QR never grants access or starts a connection.
export function readInvitation() {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = 'image/png,image/jpeg'
    input.oncancel = () => resolve(new Uint8Array())
    input.onchange = async () => {
      try {
        const file = input.files[0]
        if (!file || !file.size || file.size > 8 * 1024 * 1024) throw Error('Invalid image')
        resolve(new Uint8Array(await file.arrayBuffer()))
      } catch (err) { reject(err) }
    }
    input.click()
  })
}

// No paths, filenames, URLs or media keys cross into the worker or the server.
// The object store holds random ids and authenticated ciphertext. Publish the
// encrypted index record last so a partial write can never become playable.
const chunkSize = 1024 * 1024
const utf8 = new TextEncoder()
const bookLimit = 12 * 1024 * 1024
export async function readTextFile(id) {
  const entry = files.get(id)
  if (retired || entry?.mime !== 'text/plain' || (entry.size || entry.file?.size) > bookLimit) throw Error()
  const decoder = new TextDecoder('utf-8', {fatal:true})
  if (entry.file) return decoder.decode(await entry.file.arrayBuffer())
  const pieces = []
  for (let part = 0; part * chunkSize < entry.size; part++) {
    const data = await unseal(id, part, await read('media', [id, part]))
    if (retired || files.get(id) !== entry) throw Error()
    pieces.push(decoder.decode(data, {stream:true}))
  }
  pieces.push(decoder.decode())
  return pieces.join('')
}
const streams = new Map()
const profile = () => globalThis.bluefinConnectStorage
const available = () => !!(profile()?.mediaKey && globalThis.indexedDB && globalThis.navigator?.serviceWorker)
const setting = key => globalThis.bluefinPreferences?.getItem('bluefin.gpui.' + key)
const remember = (key, value) => globalThis.bluefinPreferences.setItem('bluefin.gpui.' + key, value)
let database, requestedPersistence = false, retired = false, revision = 0
const localRows = () => JSON.stringify([...files.values()].map(x => x.row).filter(Boolean).reverse())
export function filesRevision() { return revision }
export function fileRows() { return localRows() }

function openDatabase() {
  if (retired || !available()) throw Error('Storage unavailable')
  if (!database) database = new Promise((resolve, reject) => {
    const request = indexedDB.open('bluefin.media.v1.' + profile().namespace, 1)
    request.onupgradeneeded = () => {
      for (const name of ['index', 'media', 'pending']) request.result.createObjectStore(name)
    }
    request.onsuccess = () => {
      const db = request.result
      db.onversionchange = () => { db.close(); database = undefined }
      resolve(db)
    }
    request.onerror = () => reject(request.error)
  }).catch(e => { database = undefined; throw e })
  return database
}

async function transaction(names, mode, run) {
  const db = await openDatabase()
  if (retired) throw Error('Locked')
  return new Promise((resolve, reject) => {
    const tx = db.transaction(names, mode)
    tx.onabort = () => reject(tx.error || Error('Storage unavailable'))
    try {
      const request = run(name => tx.objectStore(name))
      tx.oncomplete = () => resolve(request?.result)
    } catch (err) { tx.abort(); reject(err) }
  })
}
const read = (name, key) => transaction(name, 'readonly', store => store(name).get(key))
const write = (name, key, value) => transaction(name, 'readwrite', store => store(name).put(value, key))

function parameters(id, position, iv) {
  return {name:'AES-GCM', iv, additionalData:utf8.encode(JSON.stringify(['bf-media-1', profile().namespace, id, position]))}
}
async function seal(id, position, bytes) {
  const iv = crypto.getRandomValues(new Uint8Array(12))
  const data = await crypto.subtle.encrypt(parameters(id, position, iv), profile().mediaKey, bytes)
  return {iv, data}
}
function unseal(id, position, {iv, data}) {
  return crypto.subtle.decrypt(parameters(id, position, iv), profile().mediaKey, data)
}
async function removeCopy(id) {
  await transaction(['index','media','pending'], 'readwrite', store => {
    store('index').delete(id)
    store('pending').delete(id)
    store('media').delete(IDBKeyRange.bound([id,0], [id,Number.MAX_SAFE_INTEGER]))
  })
  for (const [token, value] of streams) if (value.row[0] === id) streams.delete(token)
}

function progress(title) {
  const box = document.createElement('div'), label = document.createElement('div')
  const bar = document.createElement('progress')
  box.className = 'media-copy'
  box.setAttribute('role','status')
  box.append(label, bar)
  document.body.append(box)
  const start = performance.now()
  let tick = -Infinity
  label.textContent = title
  return (bytes, total, done) => {
    if (done) { box.remove(); return }
    const now = performance.now()
    if (now - tick < 250) return
    tick = now
    if (total > 0) { bar.max = total; bar.value = bytes }
    label.textContent = title + ' · ' + size(bytes) + (total ? ' of ' + size(total) : '') +
      (now - start >= 500 ? ' · ' + size(bytes * 1000 / (now - start)) + '/s' : '')
  }
}
function size(n) {
  if (!Number.isFinite(n) || n < 0) return 'Not reported'
  if (n < 1024) return n+' B'
  if (n < 1048576) return (n/1024).toFixed(1)+' KiB'
  if (n < 1073741824) return (n/1048576).toFixed(1)+' MiB'
  if (n < 1024**4) return (n/1073741824).toFixed(2)+' GiB'
  return (n/1024**4).toFixed(2)+' TiB'
}

let storageHost
export function setStorageHost(call, scope, discover) {
  storageHost = typeof call === 'function' && /^[a-f0-9]{64}$/.test(scope)
    ? {call, scope, discover, label:'Linked library'} : undefined
  document.getElementById('media-storage')?.close()
}
const destinationMode = () => setting('saveDestination') || 'auto'
const remoteSelected = () => destinationMode() === 'remote'
const emptyBlock = new Uint8Array(0)
function currentHost(host) {
  return !retired && host && (host.parent || host) === storageHost
}
async function remote(host, action, bytes = emptyBlock) {
  if (!currentHost(host)) throw Error('Storage disconnected')
  const result = await host.call(JSON.stringify(action), bytes)
  if (!currentHost(host)) throw Error('Storage changed')
  if (typeof result === 'string') return JSON.parse(result)
  if (!(result instanceof Uint8Array) || result.length <= 28) throw Error('Incomplete block')
  return {iv:result.slice(0,12), data:result.slice(12).buffer}
}

// Only time out read-only discovery. Once a write starts it stays on that
// exact grant. Never replay a partially consumed stream on another machine.
async function within(deadline, read) {
  let timer
  try {
    return await Promise.race([
      read(),
      new Promise(resolve => { timer = setTimeout(resolve, Math.max(0, deadline - performance.now())) })
    ])
  } catch { return undefined }
  finally { clearTimeout(timer) }
}
const GiB = 1024 ** 3
async function automaticDestination(primary, bytes) {
  if (!currentHost(primary)) return
  const deadline = performance.now() + 3500
  const local = within(deadline, () => navigator.storage?.estimate?.())
  const offers = new Map()
  function probe(host) {
    offers.set(host.scope, {host, result:within(deadline, () => remote(host,{op:'capacity'}))})
  }
  probe(primary)
  if (typeof primary.discover === 'function') {
    const routes = await within(deadline, () => primary.discover())
    if (!currentHost(primary)) return
    for (const [scope, label, call] of routes || []) {
      if (!/^[a-f0-9]{64}$/.test(scope) || typeof call !== 'function') continue
      if (scope === primary.scope) primary.label = label
      else if (!offers.has(scope)) probe({scope, label, call, parent:primary})
    }
  }
  const space = await local
  const localFree = Number.isFinite(space?.quota) && Number.isFinite(space?.usage)
    ? Math.max(0, space.quota - space.usage) : null
  // The linked store charges for the nonce and tag on each block plus the
  // encrypted index. Use the protocol maximum for the index.
  const need = bytes ? bytes + 28*Math.ceil(bytes/chunkSize) + 8192 : chunkSize + 28 + 8192
  let best
  for (const {host, result} of offers.values()) {
    const view = await result
    if (!currentHost(host) || view?.writable !== true ||
        !Number.isSafeInteger(view.available) || view.available < need) continue
    const free = view.available
    const populated = view.populated === true
    // Prefer a real media library over comparable empty storage. Avoid using
    // a nearly full peer when the browser still has ample space.
    if (localFree === null ? free < GiB :
        free <= localFree && (!populated || free < GiB)) continue
    const score = free * (populated ? 2 : 1)
    if (!best || score > best.score) best = {host, free, score}
  }
  return best
}
function downloadPlan() {
  return {primary:storageHost, mode:destinationMode(), pin:setting('saveHost'), key:profile()?.mediaKey}
}
function checkPlan(plan) {
  if (retired || !available() || plan.key !== profile().mediaKey || plan.mode !== destinationMode() ||
      (plan.mode !== 'local' && plan.primary !== storageHost) ||
      (plan.mode === 'remote' && (!plan.primary || plan.pin !== plan.primary.scope || plan.pin !== setting('saveHost'))))
    throw Error('Download destination changed')
}
function savedTo(label) {
  const note = document.createElement('div')
  note.className = 'media-copy'
  note.setAttribute('role','status')
  note.textContent = 'Saved to ' + label + ' · encrypted'
  document.body.append(note)
  setTimeout(() => note.remove(), 3500)
}
const packed = ({iv, data}) => {
  const block = new Uint8Array(12 + data.byteLength)
  block.set(iv)
  block.set(new Uint8Array(data),12)
  return block
}
async function saveCopy(entry, body, total, host = null, started = false) {
  if (!host && !requestedPersistence && navigator.storage?.persist) {
    requestedPersistence = true
    void navigator.storage.persist().catch(() => false)
  }
  const id = entry.row[0], reader = body.getReader()
  const update = progress(host ? 'Saving to ' + host.label : 'Saving on this device')
  const put = async (part, value) => {
    const block = await seal(id,part,value)
    if (host) await remote(host,{op:'append',id,part},packed(block))
    else await write('media',[id,part],block)
  }
  let offset = 0, bytes = 0, part = 0
  const buffer = new Uint8Array(chunkSize)
  try {
    if (host) { if (!started) await remote(host,{op:'start',id}) }
    else await write('pending', id, Date.now())
    while (!retired) {
      const {value, done} = await reader.read()
      if (done) break
      for (let start = 0; start < value.length;) {
        const n = Math.min(chunkSize - offset, value.length - start)
        buffer.set(value.subarray(start, start + n), offset)
        offset += n
        start += n
        bytes += n
        if (entry.mime === 'text/plain' && bytes > bookLimit) throw Error('Book too large')
        if (offset === chunkSize) {
          await put(part, buffer)
          part++
          offset = 0
        }
      }
      update(bytes, total)
    }
    if (retired || !bytes || (total && total !== bytes)) throw Error('Incomplete file')
    if (offset) await put(part, buffer.subarray(0,offset))
    const info = {row:entry.row, mime:entry.mime, size:bytes}
    const index = await seal(id, 'index', utf8.encode(JSON.stringify(info)))
    if (host) {
      await remote(host,{op:'finish',id,bytes:bytes+28*Math.ceil(bytes/chunkSize)},packed(index))
      return
    }
    await transaction(['index','pending'], 'readwrite', store => {
      store('index').add(index, id)
      store('pending').delete(id)
    })
    entry.size = bytes
  } catch (error) {
    await reader.cancel().catch(() => {})
    if (host) await remote(host,{op:'delete',id}).catch(() => {})
    else await removeCopy(id).catch(() => {})
    throw error
  } finally {
    reader.releaseLock()
    update(0,0,true)
  }
}

export async function restoreFiles() {
  if (!available()) return localRows()
  try {
    const ids = name => transaction(name, 'readonly', store => store(name).getAllKeys())
    for (const id of await ids('pending')) {
      if ((await read('pending', id)) < Date.now() - 86400000) await removeCopy(id)
    }
    let skipped = 0
    for (const id of await ids('index')) {
      try {
        const entry = JSON.parse(new TextDecoder().decode(await unseal(id,'index',await read('index',id))))
        if (entry.row[0] !== id || ![...types.values()].includes(entry.mime) ||
            !Number.isSafeInteger(entry.size) || entry.size <= 0) throw Error()
        if (entry.row.length === 5) entry.row.push(false)
        if (!files.has(id)) files.set(id, entry)
      } catch { skipped++ }
    }
    if (skipped) window.alert('Some saved files could not be unlocked. Their encrypted copies were left intact.')
  } catch { window.alert('Couldn’t open media storage. Your other sources are available.') }
  return localRows()
}

// Grant a fresh, unguessable playback handle to this document only. A seek
// reads just the requested parts, with one decrypted block in flight per pull.
async function answer(event) {
  const message = event.data
  if (message?.op !== 'bluefin-local-read' || !event.ports[0] ||
      event.source !== navigator.serviceWorker.controller) return
  const port = event.ports[0]
  try {
    const {token, part} = message, entry = streams.get(token)
    if (retired || !entry) throw Error()
    if (part === -1) port.postMessage({size:entry.size, mime:entry.mime, chunkSize})
    else {
      if (!Number.isSafeInteger(part) || part < 0 || part >= Math.ceil(entry.size / chunkSize)) throw Error()
      const id = entry.row[0]
      const data = await unseal(id, part, await read('media',[id,part]))
      if (retired || !streams.has(token)) throw Error()
      port.postMessage({data}, [data])
    }
  } catch { port.postMessage(null) }
  finally { port.close() }
}
if (typeof window !== 'undefined') {
  navigator.serviceWorker?.addEventListener('message', answer)
  function retire() {
    retired = true
    storageHost = undefined
    streams.clear()
    files.clear()
    database?.then(db => db.close()).catch(() => {})
  }
  window.addEventListener('bluefin-retire-media', retire)
  window.addEventListener('pagehide', retire)
  window.bluefinLocalDownloads = {
    enabled() { return available() && setting('saveDestination') !== 'picker' },
    plan: downloadPlan,
    async save(response, name, plan = downloadPlan()) {
      const ext = name.split('.').pop().toLowerCase()
      const mime = (response.headers.get('content-type') || '').split(';')[0].trim().toLowerCase()
      const format = [...types.values()].includes(mime) ? mime : types.get(ext)
      if (!format || (format !== 'text/plain' && !document.createElement('video').canPlayType(format))) {
        await response.body.cancel()
        throw Error('Unsupported media')
      }
      const id = crypto.randomUUID()
      const row = [id, name.replace(/\.[^.]+$/, ''), format.startsWith('audio/'), ext === 'm4b', id, format === 'text/plain']
      const entry = {row, mime:format}
      const length = response.headers.has('content-encoding') ? 0 : Number(response.headers.get('content-length'))
      const total = Number.isSafeInteger(length) && length > 0 ? length : 0
      try {
        checkPlan(plan)
        let host
        if (plan.mode === 'remote') host = plan.primary
        if (plan.mode === 'auto') {
          const choice = await automaticDestination(plan.primary, total)
          checkPlan(plan)
          host = choice?.host
          if (host) {
            // A grant can be withdrawn between discovery and Start. The body
            // is still untouched, so an automatic save can stay in this browser.
            try { await remote(host,{op:'start',id}) }
            catch { checkPlan(plan); host = undefined }
          }
        }
        await saveCopy(entry, response.body, total, host, !!host && plan.mode === 'auto')
        if (!host) {
          files.set(id, entry)
          revision++
        }
        savedTo(host?.label || 'this browser')
      } catch (error) {
        await response.body.cancel().catch(() => {})
        throw error
      }
    }
  }
}

async function restoreRemote(host, info) {
  const id = info.row[0]
  let part = 0
  // A new local ID prevents a failed restore from overwriting any local copy.
  const local = crypto.randomUUID()
  const entry = {row:info.row.slice(), mime:info.mime}
  entry.row[0] = entry.row[4] = local
  const stream = new ReadableStream({
    async pull(controller) {
      if (part >= Math.ceil(info.size/chunkSize)) return controller.close()
      const data = await remote(host,{op:'read',id,part})
      const bytes = new Uint8Array(await unseal(id,part,data))
      if (bytes.length !== Math.min(chunkSize,info.size-part*chunkSize)) throw Error('Invalid block')
      part++
      controller.enqueue(bytes)
    }
  })
  await saveCopy(entry,stream,info.size)
  files.set(local,entry)
  revision++
}
// Keep the title and navigation outside the scrolling content. WebKit can
// shrink just the visual viewport while the keyboard covers the layout.
function showSettings(dialog) {
  const view = window.visualViewport
  const fit = () => {
    if (!view || !dialog.open) return
    dialog.style.setProperty('--view-height', view.height+'px')
    dialog.style.setProperty('--view-top', view.offsetTop+'px')
    const field = document.activeElement
    if (dialog.contains(field) && field.matches('input,select')) {
      field.scrollIntoView({block:'nearest'})
    }
  }
  dialog.showModal()
  view?.addEventListener('resize',fit)
  view?.addEventListener('scroll',fit)
  dialog.addEventListener('close',()=>{
    view?.removeEventListener('resize',fit)
    view?.removeEventListener('scroll',fit)
  },{once:true})
  fit()
}

function connectSettings(dialog, connect) {
  const header = dialog.querySelector('header')
  const body = dialog.querySelector('.settings-body')
  dialog.querySelector('h2').textContent = 'Bluefin Connect'
  const navigation = document.createElement('nav')
  navigation.setAttribute('aria-label','Connect settings')
  const devices = document.createElement('section')
  const activity = document.createElement('section')
  const storage = document.createElement('section')
  devices.innerHTML = '<div class="link-actions"><button class="add-device">Link a device</button></div>'+
    '<details class="network-links"><summary>Links on this browser</summary><p></p>'+
    '<label hidden><input role="switch" type="checkbox"> Share automatically</label><small></small>'+
    '<div class="network-list"></div></details>'
  add(activity,'h3','Library activity')
  add(activity,'p','Open a linked library with its owner passkey to see activity.')
  storage.append(...body.children)
  const panels = {Access:devices,Activity:activity,Storage:storage}
  const choose = active => {
    for (const [key,panel] of Object.entries(panels)) panel.hidden = active !== key
    for (const item of navigation.children) item.setAttribute('aria-pressed',String(item.textContent===active))
    body.scrollTop = 0
  }
  for (const [name,panel] of Object.entries(panels)) {
    const item = document.createElement('button')
    panel.id = 'connect-'+name.toLowerCase()
    panel.setAttribute('aria-label',name)
    item.setAttribute('aria-controls',panel.id)
    item.textContent = name
    item.onclick = () => choose(name)
    navigation.append(item)
    body.append(panel)
  }
  header.append(navigation)
  choose('Access')
  connect.dispatchEvent(new CustomEvent('bluefin-connect-panel',{detail:devices}))
  return {devices,activity,storage}
}

const missing = 'Not reported'
const count = n => Number.isFinite(n) ? n.toLocaleString() : missing
function dateLabel(value) {
  const date = new Date(value)
  return value > 0 && Number.isFinite(date.valueOf())
    ? date.toLocaleString(undefined,{dateStyle:'medium',timeStyle:'short'}) : missing
}
function accessState(d) {
  if (d.usage?.revoked) return 'Revoked'
  if (d.usage?.expires > 0 && d.usage.expires <= Date.now()) return 'Expired'
  if (d.active === false) return 'Pending'
  if (d.rules?.library === false) return 'Library paused'
  if (d.rules?.media === false) return 'Browse only'
  if (!d.direct) return 'Read only'
  if (Object.keys(d.rules || {}).length) return 'Custom access'
  return d.enabled ? 'Playback & services' : 'Read only'
}
// A local nickname is valid only for this enrollment on this library.
const nicknameKey = (host,d) => 'connect.name.'+host.scope+'.'+d.registration
const identityLabel = (host,d) => (d.registration && setting(nicknameKey(host,d))) ||
  d.usage?.label || d.label || 'Bluefin '+(d.device || d.registration || '').slice(0,12)
function add(parent,kind,content) {
  const node = document.createElement(kind)
  node.textContent = content
  parent.append(node)
  return node
}
function activityReport(panel, host, access, reload) {
  if (!panel) return
  panel.replaceChildren()
  add(panel,'h3','Library activity')
  if (!access) {
    add(panel,'p','Open this library with the owner passkey to see device activity.')
    add(panel,'button','Refresh activity').onclick = reload
    return
  }
  const devices = [...access.devices,...(access.shares || [])]
  const recent = d => Math.max(d.usage?.last || 0,d.usage?.played || 0,d.usage?.stopped || 0)
  devices.sort((a,b)=>recent(b)-recent(a))
  add(panel,'p',devices.some(d=>d.usage) ?
    'Playback covers the last 30 days. Requests include automatic checks.' :
    'No device activity reported by this library.')
  add(panel,'button','Refresh activity').onclick = reload
  for (const device of devices) {
    const u = device.usage
    const card = add(panel,'details','')
    const summary = add(card,'summary',identityLabel(host,device))
    add(summary,'small',accessState(device)+' · '+(recent(device) ? dateLabel(recent(device)) : 'No recorded activity'))
    if (!u) { add(card,'p','No report for this device.'); continue }
    const dl = add(card,'dl','')
    const stat = (key,value) => {add(dl,'dt',key);add(dl,'dd',value)}
    stat('Device ID',(device.device || device.registration).slice(0,12))
    stat('Passkey account',u.account || missing)
    stat('Linked',dateLabel(u.linked))
    stat('Expires',dateLabel(u.expires))
    stat('Tracking since',dateLabel(u.since))
    stat('Last request',dateLabel(u.last))
    stat('Requests',count(u.calls))
    stat('Blocked by policy',count(u.denied))
    stat('Media sent',size(u.media))
    stat('Encrypted storage',size(u.stored))
    stat('Playback starts',count(u.plays))
    stat('Last play',dateLabel(u.played))
    stat('Conversion CPU',Number.isFinite(u.cpu) ? count(u.cpu/1000)+' s' : missing)
  }
  if (devices.length) add(panel,'small','Devices with the same passkey account may share storage. Their totals can overlap.')
}

function linkedSettings(dialog,destination,sections,explainDestination) {
  const host = storageHost
  if (!host && !remoteSelected() && !sections) return
  const body = dialog.querySelector('.settings-body')
  const panel = document.createElement('section')
  const downloads = document.createElement('section')
  if (sections) sections.devices.append(panel)
  const storage = sections?.storage || body
  storage.append(downloads)
  const note = document.createElement('p'), list = document.createElement('div')
  const feedback = dialog.querySelector('.settings-feedback')
  note.setAttribute('role','status')
  add(panel,'h3','Library access')
  panel.append(note,list)
  const option = new Option('Linked library · encrypted','remote')
  option.disabled = true
  destination.add(option)
  if (remoteSelected()) destination.value = 'remote'
  const run = async fn => {
    if (dialog.hasAttribute('aria-busy')) return
    dialog.setAttribute('aria-busy','true')
    feedback.textContent = ''
    panel.inert = downloads.inert = true
    try { await fn() }
    catch {
      if (dialog.open) {
        await reload()
        feedback.textContent = 'Couldn’t confirm the change. Check the current setting before trying again.'
      }
    } finally {
      panel.inert = downloads.inert = false
      dialog.removeAttribute('aria-busy')
    }
  }
  const button = (parent,label,fn) => {
    const el = add(parent,'button',label)
    el.onclick = () => run(fn)
    if (/^(Delete|Disconnect|Revoke)/.test(label)) el.className = 'danger'
    return el
  }
  let generation=0
  const refresh = async (action={op:'status'}) => {
    const scroll = body.scrollTop
    const openDefaults = !!list.querySelector('.permission-defaults[open]')
    const epoch=++generation
    const view = await remote(host,action)
    if (epoch!==generation || !dialog.open) return
    list.replaceChildren()
    downloads.replaceChildren()
    add(downloads,'h3','Linked storage')
    const description = add(downloads,'p',view.writable ?
      (view.unlimited ? size(view.used)+' used · No Bluefin limit. The storage pool sets available space.' :
        size(view.used)+' of '+size(view.quota)+' used on the library.') :
      'Read only for storage. This device can’t save downloads to the library.')
    if (action.op !== 'status') void explainDestination()
    activityReport(sections?.activity,host,view.access,()=>run(reload))
    option.disabled = !view.writable || !available()
    if (view.writable && available() && remoteSelected() && setting('saveHost')!==host.scope) {
      option.disabled=true
      description.textContent+=' Your previous destination is disconnected.'
      button(downloads,'Use this library for new downloads',async()=>{
        remember('saveHost',host.scope)
        await refresh()
      })
    }
    if (sections && view.access) {
      const a = view.access
      const counts = new Map()
      for (const d of a.devices) {
        const state = accessState(d)
        const key = ['Pending','Expired','Revoked','Library paused'].includes(state)
          ? state.toLowerCase() : 'approved'
        counts.set(key,(counts.get(key) || 0)+1)
      }
      note.textContent = ['Owner verified', ...Array.from(counts,([key,n])=>n+' '+key)].join(' · ')
      const defaults = document.createElement('details')
      defaults.className='permission-defaults'
      defaults.open=openDefaults
      add(defaults,'summary','Sharing defaults')
      add(defaults,'p','New direct links '+(a.default?'can':'cannot')+' use storage, requests, recording and conversion. Devices linked through others get read-only access.')
      if (!a.devices.length) add(list,'p','No devices registered with this library.')
      const owned = a.devices.filter(d=>d.direct && d.owned && d.active)
      if (owned.length) {
        for (const enabled of [false,true]) {
          if (owned.every(d=>['storage','compute','requests'].every(key=>(d.rules?.[key] ?? d.enabled)===enabled))) continue
          const label=enabled?'Allow resources on my devices':'Make my devices read only'
          button(defaults,label,async()=>{
            if (window.confirm(label+'? This affects '+owned.length+' enrolled devices on this library.'))
              await refresh({op:'ownedResources',enabled})
          })
        }
      }
      for (const d of a.devices) {
        const name = 'Bluefin '+d.device.slice(0,12)
        const card = document.createElement('article')
        list.append(card)
        const label = document.createElement('strong')
        label.textContent = identityLabel(host,d)
        card.append(label)
        add(card,'p',(d.direct?(d.owned?'Your device':'Direct link'):'Linked through another device')+' · '+accessState(d))
        const actions = document.createElement('div')
        if (d.registration && d.active) {
          const details = document.createElement('details')
          details.className = 'device-permissions'
          const summary = document.createElement('summary')
          summary.textContent = 'Permissions'
          summary.setAttribute('aria-label','Permissions for '+label.textContent)
          details.append(summary)
          const identifier = document.createElement('p')
          identifier.textContent = name+(d.usage?.account?' · Account '+d.usage.account:'')
          details.append(identifier)
          const nickname = document.createElement('input')
          nickname.type = 'text'
          nickname.setAttribute('aria-label','Device nickname')
          nickname.placeholder = d.usage?.label || 'Device nickname'
          nickname.value = setting(nicknameKey(host,d)) || ''
          nickname.autocomplete = 'off'
          nickname.maxLength = 48
          nickname.onchange = () => {
            try {
              remember(nicknameKey(host,d),nickname.value.trim())
              label.textContent = identityLabel(host,d)
              summary.setAttribute('aria-label','Permissions for '+label.textContent)
              activityReport(sections?.activity,host,a,()=>run(reload))
            } catch { note.textContent = 'Couldn’t save this nickname in your profile.' }
          }
          add(details,'small','Nickname in this browser')
          details.append(nickname)
          card.append(details)
          const controls = d.rules ? [
            ['library','Browse library',true],
            ['media','Play and download media files',true],
            ['sharing','Share read-only access with others',true]
          ] : []
          if (d.direct && d.rules) controls.push(
            ['compute','Convert media on the library server',d.enabled],
            ['storage','Store encrypted copies on the library',d.enabled],
            ['requests','Request media and manage recordings',d.enabled]
          )
          const target = {device:d.device,registration:d.registration}
          for (const [rule,text,fallback] of controls) {
            const label = document.createElement('label'), check = document.createElement('input')
            check.type = 'checkbox'
            check.setAttribute('role','switch')
            check.checked = d.rules?.[rule] ?? fallback
            check.disabled = d.rules?.library === false && !['library','storage'].includes(rule)
            check.onchange = async () => {
              const enabled = check.checked
              check.checked = !enabled
              await run(()=>refresh({op:'permission',...target,rule,enabled}))
            }
            label.append(check,document.createTextNode(text))
            details.append(label)
            if (action.op === 'permission' && action.registration === d.registration && action.rule === rule) {
              details.open = true
              requestAnimationFrame(() => {
                if (!check.isConnected || !dialog.open) return
                if (sections.devices.hidden) return
                body.scrollTop = scroll
                check.focus({preventScroll:true})
              })
            }
          }
          details.append(actions)
          const help = document.createElement('small')
          help.textContent = 'Changing access does not erase files already downloaded.'
          details.append(help)
          if (d.direct && d.rules) button(details,'Disconnect from this network', async () => {
            if (window.confirm('Remove '+name+' from this library’s network and withdraw its dependent shares?'))
              await refresh({op:'disconnect',...target})
          })
        }
        if (!d.active) {
          add(card,'small','Waiting for this device to finish connecting.')
          if (d.direct) {
            const pending = add(card,'details','')
            add(pending,'summary','Services after approval')
            pending.append(actions)
          }
        }
        if (!d.direct) continue
        if (!actions.parentNode) card.append(actions)
        const allServices = ['storage','compute','requests'].every(key=>d.rules?.[key] ?? d.enabled)
        button(actions,allServices?'Make read only':'Allow all services',async()=>{
          const prompt = (allServices?'Disable':'Enable')+' storage, requests, recording and conversion for '+name+'? This resets individual service choices.'
          if (window.confirm(prompt)) await refresh({op:'resources',enabled:!allServices,device:d.device})
        })
        if (d.active) button(actions,d.owned?'Remove from my devices':'Mark as my device',async()=>{
          if (window.confirm((d.owned?'Remove the owner link for ':'Link this authenticated device to your owner profile only if you recognize it. ')+name+'? This keeps the existing storage permissions.'))
            await refresh({op:'enroll',device:d.device,enabled:!d.owned})
        })
      }
      list.append(defaults)
      if (a.shares?.length) {
        const heading = document.createElement('h4')
        heading.textContent = 'Shared through linked devices'
        list.append(heading)
        for (const share of a.shares) {
          const {label,registration} = share
          const name = label+' · '+registration.slice(0,8)
          add(list,'p',name+' · '+accessState(share))
          button(list,'Revoke this share',async () => {
            if (window.confirm('Withdraw access for '+name+' and any shares made through it?'))
              await refresh({op:'revokeShare',registration})
          })
        }
      }
      if (a.automatic || a.default) button(defaults,a.default?'Turn off for all direct links':'Allow direct links',async()=>{
        if (window.confirm(a.default?'Turn off shared resources for all direct links and clear individual exceptions?':'Allow existing and future direct links to use resources unless individually disabled?'))
          await refresh({op:'resources',enabled:!a.default})
      })
    } else if (sections) {
      note.textContent = (view.writable ? 'Storage allowed. ' : 'Read only for storage. ')+
        'Only the library owner can manage device permissions.'
    }
    if (!sections) button(downloads,'Refresh linked storage',reload)
    if (!view.writable) return
    const a = view.access
    if (Number.isSafeInteger(a?.ceiling) && a.ceiling>0 && Number.isFinite(view.quota)) {
      const quota = document.createElement('label')
      quota.textContent = 'Space for encrypted downloads'
      const limits = document.createElement('select')
      const options = new Set([a.ceiling, view.quota])
      for (let n=2097152; n<a.ceiling; n*=2) if (n>=1073741824 || a.ceiling<1073741824) options.add(n)
      for (const n of [...options].sort((x,y)=>x-y)) {
        limits.add(new Option(size(n)+(n===a.ceiling?' · host maximum':''),String(n),false,n===view.quota))
      }
      quota.append(limits)
      downloads.append(quota)
      button(downloads,'Apply limit',async()=>{
        const bytes=Number(limits.value)
        if (bytes<view.used && !window.confirm('This will pause new downloads until usage falls below the limit. Keep all current files and continue?')) return
        await refresh({op:'limit',bytes})
      })
      add(downloads,'small','This limit applies to linked downloads, including other devices. It does not delete files or limit recordings.')
    }
    if (!available()) return
    add(downloads,'h4','Your encrypted copies')
    if (!view.items?.length) {
      add(downloads,'p','No copies saved here yet.')
      return
    }
    // Bound index traffic on mobile, especially for an owner checking a grant.
    const more = async start => {
      for (const item of view.items.slice(start,start+8)) {
        if (epoch!==generation || !dialog.open) return
        const id=item.id
        let info
        if (item.ready) try {
          const data=await remote(host,{op:'index',id})
          const parsed=JSON.parse(new TextDecoder().decode(await unseal(id,'index',data)))
          if (parsed.row[0]===id && [...types.values()].includes(parsed.mime) && Number.isSafeInteger(parsed.size) && parsed.size>0 &&
              parsed.size+28*Math.ceil(parsed.size/chunkSize)===item.size) info=parsed
        } catch {}
        if (epoch!==generation || !dialog.open) return
        const name=info?.row[1] || (item.ready?'Locked copy':'Unfinished copy')
        add(downloads,'p',name+' · '+size(item.size))
        if (info) button(downloads,'Copy to this browser',async()=>{
          await restoreRemote(host,info)
          add(downloads,'p','Encrypted copy saved on this device.')
        })
        button(downloads,'Delete linked copy',async()=>{
          if (!window.confirm('Delete '+name+' from linked storage?')) return
          await remote(host,{op:'delete',id})
          await refresh()
        })
      }
      if ((start+8<view.items.length || view.more) && epoch===generation && dialog.open) {
        const next=button(downloads,'Show more copies',async()=>{
          next.remove()
          if (start+8 < view.items.length) return more(start+8)
          const page = await remote(host,{op:'copies',after:view.items.at(-1).id})
          view.items = page.items
          view.more = page.more
          await more(0)
        })
      }
    }
    await more(0)
  }
  const reload = async () => {
    if (!dialog.open) return
    feedback.textContent = ''
    note.textContent = 'Checking library access…'
    const expected = generation+1
    try { await refresh() }
    catch {
      if (expected !== generation || !dialog.open) return
      option.disabled = true
      list.replaceChildren()
      note.textContent='Can’t reach the library. Check your connection and try again.'
      downloads.replaceChildren()
      add(downloads,'h3','Linked storage')
      add(downloads,'p','The library is unavailable. Check your connection and try again.')
      button(downloads,'Try again',reload)
      if (sections) {
        sections.activity.textContent='Activity is unavailable while the library is disconnected.'
        button(sections.activity,'Try again',reload)
      }
    }
  }
  if (host) {
    if (sections) {
      button(panel,'Refresh access',reload)
      sections.activity.textContent = 'Checking library activity…'
    }
    downloads.textContent = 'Checking linked storage…'
    void reload()
  } else {
    note.textContent='Open a linked library to see its permissions and activity.'
    if (sections) sections.devices.querySelector('.network-links').open=true
    if (remoteSelected()) {
      add(downloads,'h3','Download location unavailable')
      add(downloads,'p','Reconnect your saved library or choose another download location.')
    }
  }
}

export function storageSettings() {
  const dialog = document.createElement('dialog')
  dialog.id = 'media-storage'
  dialog.setAttribute('aria-labelledby','media-heading')
  dialog.innerHTML = '<header><h2 id="media-heading" tabindex="-1" autofocus>Storage</h2>'+
    '<form method="dialog"><button class="close">Done</button></form></header>'+
    '<p class="settings-feedback" role="alert"></p><div class="settings-body">'+
    '<section><h3>This browser</h3><p id="storage-status" role="status"></p>'+
    '<div class="local-controls"><label>Download media to <select><option value="auto">Automatic · encrypted</option>'+
    '<option value="local">This browser · encrypted</option>'+
    '<option value="picker">Choose a file each time · unencrypted</option></select></label>'+
    '<small id="download-location" role="status"></small>'+
    '<label><input role="switch" type="checkbox"> Keep local copies of files I add</label>'+
    '<small>Clearing website data removes browser copies. Keep your originals. A .bf backup saves only your profile.</small>'+
    '<button id="media-protect">Protect against automatic cleanup</button><ul></ul></div></section></div>'
  const connect = document.querySelector('#connect-dialog[open]')
  document.body.append(dialog)
  const status = dialog.querySelector('#storage-status'), protect = dialog.querySelector('#media-protect')
  const input = dialog.querySelector('input'), destination = dialog.querySelector('select')
  const recommendation = dialog.querySelector('#download-location')
  let refreshId = 0
  async function explainDestination() {
    const version = ++refreshId
    if (destinationMode() !== 'auto') {
      recommendation.textContent = ({local:'Downloads stay in this browser.',picker:'Files saved this way are not encrypted by Bluefin.',
        remote:'Downloads only go to the library you selected.'})[destinationMode()] || ''
      return
    }
    const primary = storageHost
    recommendation.textContent = 'Checking available storage…'
    const choice = await automaticDestination(primary, 0)
    if (refreshId !== version || !dialog.open || storageHost !== primary) return
    if (choice) {
      const {host, free} = choice
      recommendation.textContent = 'Preferred now · ' + host.label + ' · ' + size(free) + ' available. ' +
        'Downloads stay private. If the library is full or offline, Bluefin uses this browser.' +
        (host.parent ? ' Open ' + host.label + ' in Connect to manage its copies.' : '')
    } else {
      recommendation.textContent = 'This browser for now. Bluefin checks linked libraries for space and permission before each download.'
    }
  }
  const refresh = async () => {
    const [space, protectedStorage] = await Promise.all([
      navigator.storage?.estimate?.().catch(() => null), navigator.storage?.persisted?.().catch(() => false)])
    status.textContent = (space?.quota ? size(space.usage) + ' of ' + size(space.quota) + ' used by this site. ' : '') +
      (protectedStorage ? 'Protected against automatic cleanup.' : 'The browser may clear this data.')
    protect.hidden = protectedStorage || !navigator.storage?.persist
  }
  if (available()) {
    input.checked = setting('keepMedia') !== 'false'
    input.onchange = () => remember('keepMedia', String(input.checked))
    destination.querySelector('[value="picker"]').disabled = !window.showSaveFilePicker
    destination.value = destinationMode()
    destination.onchange = () => {
      if (destination.value==='remote') {
        if (!storageHost || destination.selectedOptions[0]?.disabled) return
        remember('saveHost',storageHost.scope)
      }
      remember('saveDestination', destination.value)
      void explainDestination()
    }
    protect.onclick = async () => {
      const ok = await navigator.storage.persist().catch(() => false)
      await refresh()
      if (!ok) status.textContent += ' Protection was not granted.'
    }
    for (const [id, entry] of files) {
      if (!entry.size) continue
      const item = document.createElement('li'), button = document.createElement('button')
      item.textContent = entry.row[1] + ' · ' + size(entry.size) + ' '
      button.textContent = 'Delete copy'
      button.onclick = async () => {
        if (!window.confirm('Delete this browser copy? Your original will be kept.')) return
        button.disabled = true
        try {
          await removeCopy(id)
          files.delete(id)
          revision++
          item.remove()
          await refresh()
        } catch { button.disabled = false; status.textContent = 'Couldn’t remove the copy.' }
      }
      item.append(button)
      dialog.querySelector('ul').append(item)
    }
    void refresh()
  } else {
    dialog.querySelector('.local-controls').hidden = true
    status.textContent = 'Encrypted storage isn’t available in this session. Files you add here last until you lock or close the tab.'
  }
  const sections = connect && connectSettings(dialog,connect)
  showSettings(dialog)
  linkedSettings(dialog,destination,sections,explainDestination)
  if (available()) void explainDestination()
  return new Promise(resolve => {
    dialog.onclose = () => { dialog.remove(); resolve(localRows()) }
  })
}

// Only a destination is saved. Authentication belongs to the user's service.
export function requestSettings() {
  const dialog = document.createElement('dialog')
  dialog.id = 'request-site'
  dialog.setAttribute('aria-labelledby', 'request-heading')
  dialog.innerHTML = '<h2 id="request-heading" tabindex="-1" autofocus>Request website</h2>' +
    '<p>Open movies and shows on your own service from Where to watch. Sign in on that website.</p>' +
    '<form><label>HTTPS website address<input type="url" required autocomplete="off" placeholder="https://requests.example.org"></label>' +
    '<small>Use a service with /movie/ and /tv/ pages based on TMDB IDs. Leave out passwords and API keys.</small><p role="alert"></p><button>Save</button><button type="button">Remove</button><button type="button">Cancel</button></form>'
  document.body.append(dialog)
  const form = dialog.querySelector('form'), input = form.querySelector('input')
  const error = form.querySelector('[role=alert]'), [, remove, cancel] = form.querySelectorAll('button')
  input.value = setting('requestSite') || ''
  remove.hidden = !input.value
  const save = value => {
    try { remember('requestSite', value); dialog.close() }
    catch { error.textContent = 'Couldn’t update this profile.' }
  }
  form.onsubmit = event => {
    event.preventDefault()
    let url
    try { url = new URL(input.value) } catch {}
    if (url?.protocol !== 'https:' || url.username || url.password || /[?#]/.test(url.href)) {
      error.textContent = 'Enter an HTTPS address without credentials, query or fragment.'
      return
    }
    save(url.href)
  }
  remove.onclick = () => save('')
  cancel.onclick = () => dialog.close()
  dialog.onclose = () => dialog.remove()
  showSettings(dialog)
}
