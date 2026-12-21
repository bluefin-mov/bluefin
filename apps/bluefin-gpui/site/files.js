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
const size = n => n >= 1073741824 ? (n / 1073741824).toFixed(2)+' GiB' : n < 1024 * 1024 ? Math.round(n / 1024) + ' KB' : (n / 1048576).toFixed(1) + ' MB'

let storageHost
export function setStorageHost(call, scope) {
  storageHost = typeof call === 'function' && /^[a-f0-9]{64}$/.test(scope) ? {call, scope} : undefined
  document.getElementById('media-storage')?.close()
}
const remoteSelected = () => setting('saveDestination') === 'remote'
const emptyBlock = new Uint8Array(0)
async function remote(host, action, bytes = emptyBlock) {
  if (retired || !host || host !== storageHost) throw Error('Storage disconnected')
  const result = await host.call(JSON.stringify(action), bytes)
  if (retired || host !== storageHost) throw Error('Storage changed')
  if (typeof result === 'string') return JSON.parse(result)
  if (!(result instanceof Uint8Array) || result.length <= 28) throw Error('Incomplete block')
  return {iv:result.slice(0,12), data:result.slice(12).buffer}
}
const packed = ({iv, data}) => {
  const block = new Uint8Array(12 + data.byteLength)
  block.set(iv)
  block.set(new Uint8Array(data),12)
  return block
}
async function saveCopy(entry, body, total, host = null) {
  if (!host && !requestedPersistence && navigator.storage?.persist) {
    requestedPersistence = true
    void navigator.storage.persist().catch(() => false)
  }
  const id = entry.row[0], reader = body.getReader()
  const update = progress(host ? 'Saving to linked storage' : 'Saving on this device')
  const put = async (part, value) => {
    const block = await seal(id,part,value)
    if (host) await remote(host,{op:'append',id,part},packed(block))
    else await write('media',[id,part],block)
  }
  let offset = 0, bytes = 0, part = 0
  const buffer = new Uint8Array(chunkSize)
  try {
    if (host) await remote(host,{op:'start',id})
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
    async save(response, name) {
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
      const total = response.headers.has('content-encoding') ? 0 : Number(response.headers.get('content-length'))
      if (remoteSelected()) {
        const host = storageHost
        if (!host || setting('saveHost') !== host.scope) {
          await response.body.cancel()
          throw Error('Choose an available destination in Storage')
        }
        return saveCopy(entry,response.body,total,host)
      }
      await saveCopy(entry, response.body, total)
      files.set(id, entry)
      revision++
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
function linkedSettings(dialog,destination) {
  const host = storageHost
  if (!host && !remoteSelected()) return
  const panel = document.createElement('section')
  dialog.append(panel)
  const title = document.createElement('h3'), note = document.createElement('p'), list = document.createElement('div')
  title.textContent = 'Linked storage'
  note.setAttribute('role','status')
  panel.append(title,note,list)
  const option = new Option('Linked library · encrypted','remote')
  option.disabled = true
  destination.add(option)
  if (remoteSelected()) destination.value = 'remote'
  const button = (parent,label,fn) => {
    const el = document.createElement('button')
    el.textContent = label
    el.onclick = async () => {
      panel.inert = true
      try { await fn() }
      catch { note.textContent = 'Couldn’t confirm that change. Refresh to check the library.' }
      finally {panel.inert = false}
    }
    parent.append(el)
    return el
  }
  const line = text => {
    const el = document.createElement('p')
    el.textContent = text
    list.append(el)
    return el
  }
  let generation=0
  const refresh = async (action={op:'status'}) => {
    const epoch=++generation
    list.replaceChildren()
    option.disabled=true
    note.textContent='Checking linked storage…'
    const view = await remote(host,action)
    if (epoch!==generation || !dialog.open) return
    if (!view.writable) {
      note.textContent='Read only. The library owner controls access for directly linked devices.'
      return
    }
    option.disabled=false
    note.textContent=size(view.used)+' of '+size(view.quota)+' used on this library. Copies are encrypted for this browser profile. Keep your .bf backup.'
    if (remoteSelected() && setting('saveHost')!==host.scope) {
      option.disabled=true
      note.textContent+=' Your previous destination is disconnected.'
      button(list,'Use this library for new downloads',async()=>{
        remember('saveHost',host.scope)
        await refresh()
      })
    }
    if (view.access) {
      const a = view.access
      line('Owner verified with your passkey. New direct links '+(a.default?'can':'cannot')+' use storage, requests, recording and conversion. Introduced devices stay read only.')
      if (a.automatic || a.default) button(list,a.default?'Turn off for all direct links':'Allow direct links',async()=>{
        if (window.confirm(a.default?'Turn off shared resources for all direct links and clear individual exceptions?':'Allow existing and future direct links to use resources unless individually disabled?'))
          await refresh({op:'resources',enabled:!a.default})
      })
      const quota = document.createElement('label')
      quota.textContent = 'Space for encrypted downloads'
      const limits = document.createElement('select')
      const options = new Set([a.ceiling, view.quota])
      for (let n=2097152; n<a.ceiling; n*=2) if (n>=1073741824 || a.ceiling<1073741824) options.add(n)
      for (const n of [...options].sort((x,y)=>x-y)) {
        limits.add(new Option(size(n)+(n===a.ceiling?' · host maximum':''),String(n),false,n===view.quota))
      }
      quota.append(limits)
      list.append(quota)
      button(list,'Apply limit',async()=>{
        const bytes=Number(limits.value)
        if (bytes<view.used && !window.confirm('This will pause new downloads until usage falls below the limit. Keep all current files and continue?')) return
        await refresh({op:'limit',bytes})
      })
      line('This limit applies to all linked downloads on this library. It does not delete files or limit recordings.')
      line('My devices')
      line('On each Apple device, choose Check ownership and storage in Connect. Match all 12 characters before adding it here. Only this passkey can manage the group.')
      const owned = a.devices.filter(d=>d.direct && d.owned && d.active)
      if (owned.length) {
        for (const enabled of [false,true]) {
          if (owned.every(d=>d.enabled===enabled)) continue
          const label=enabled?'Allow resources on my devices':'Make my devices read only'
          button(list,label,async()=>{
            if (window.confirm(label+'? This affects '+owned.length+' enrolled devices on this library.'))
              await refresh({op:'ownedResources',enabled})
          })
        }
      }
      for (const d of a.devices) {
        const name = 'Bluefin '+d.device.slice(0,12)
        line(name+' · '+(d.direct?(d.owned?'Your device':'Direct link'):'Introduced')+' · '+
          (d.active?'':'Pending · ')+(d.enabled?'Can use resources':'Read only'))
        if (!d.direct) continue
        button(list,d.enabled?'Make read only':'Allow resources',async()=>{
          if (d.enabled || window.confirm('Allow '+name+' to use library storage, requests, recording and conversion?'))
            await refresh({op:'resources',enabled:!d.enabled,device:d.device})
        })
        if (d.active) button(list,d.owned?'Remove from my devices':'Mark as my device',async()=>{
          if (window.confirm((d.owned?'Remove the owner link for ':'Link this authenticated device to your owner profile only if you recognize it. ')+name+'? This keeps the existing storage permissions.'))
            await refresh({op:'enroll',device:d.device,enabled:!d.owned})
        })
      }
    }
    line('Your encrypted copies')
    if (!view.items.length) line('No copies saved here yet.')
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
        line(name+' · '+size(item.size))
        if (info) button(list,'Copy to this browser',async()=>{
          await restoreRemote(host,info)
          note.textContent='Encrypted copy saved on this device.'
        })
        button(list,'Delete linked copy',async()=>{
          if (!window.confirm('Delete '+name+' from linked storage?')) return
          await remote(host,{op:'delete',id})
          await refresh()
        })
      }
      if (start+8<view.items.length && epoch===generation && dialog.open) {
        const next=button(list,'Show more copies',async()=>{ next.remove(); await more(start+8) })
      }
    }
    await more(0)
  }
  const reload=()=>refresh().catch(()=>{note.textContent='Linked storage is unavailable. Reconnect or choose this browser to save locally.'})
  button(panel,'Refresh linked storage',reload)
  void reload()
}

export function storageSettings() {
  const dialog = document.createElement('dialog')
  dialog.id = 'media-storage'
  dialog.setAttribute('aria-labelledby','media-heading')
  dialog.innerHTML = '<form method="dialog"><button class="close">Done</button></form>' +
    '<h2 id="media-heading">Storage</h2><p id="storage-status" role="status"></p>' +
    '<section><label><input type="checkbox"> Keep encrypted copies of files I add</label>' +
    '<label>Download media to <select><option value="local">This browser · encrypted</option>' +
    '<option value="picker">Choose a file each time · unencrypted</option></select></label>' +
    '<p>Copies stay on this device. Clearing website data removes them. Keep your originals. A .bf backup saves your profile only.</p>' +
    '<button id="media-protect">Protect against automatic cleanup</button><ul></ul></section>' +
    '<p>Direct downloads are saved here by default. Requests and recordings use the linked library’s storage when its owner permits them. Other devices cannot write to this browser.</p>'
  document.body.append(dialog)
  const status = dialog.querySelector('#storage-status'), protect = dialog.querySelector('#media-protect')
  const input = dialog.querySelector('input'), destination = dialog.querySelector('select')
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
    destination.options[1].disabled = !window.showSaveFilePicker
    destination.value = window.bluefinLocalDownloads.enabled() ? 'local' : 'picker'
    destination.onchange = () => {
      if (destination.value==='remote') {
        if (!storageHost || destination.selectedOptions[0]?.disabled) return
        remember('saveHost',storageHost.scope)
      }
      remember('saveDestination', destination.value)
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
    dialog.querySelector('section').hidden = true
    status.textContent = 'Temporary session. Encrypted media needs a compatible passkey, storage and a service worker. Files last until this tab locks or closes.'
  }
  dialog.showModal()
  if (available()) linkedSettings(dialog,destination)
  return new Promise(resolve => {
    dialog.onclose = () => { dialog.remove(); resolve(localRows()) }
  })
}

// Only a destination is saved. Authentication belongs to the user's service.
export function requestSettings() {
  const dialog = document.createElement('dialog')
  dialog.id = 'request-site'
  dialog.setAttribute('aria-labelledby', 'request-heading')
  dialog.innerHTML = '<h2 id="request-heading">Request website</h2>' +
    '<p>Use a service with /movie/ and /tv/ pages identified by TMDB ID. Open it from Where to watch and sign in there. Never enter a password or API key here.</p>' +
    '<form><label>Website address<input type="url" required autocomplete="off" placeholder="https://requests.example.org"></label>' +
    '<p role="alert"></p><button>Save</button><button type="button">Remove</button><button type="button">Cancel</button></form>'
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
  dialog.showModal()
}
