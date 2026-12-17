// File handles live only in this unlocked document. Never serialize a path,
// object URL, media bytes or an HTML fragment into the library or a request.
const files = new Map()
const types = new Map(Object.entries({
  mp4: 'video/mp4', m4v: 'video/mp4', mov: 'video/quicktime', webm: 'video/webm',
  ogv: 'video/ogg', mp3: 'audio/mpeg', mpga: 'audio/mpeg', m4a: 'audio/mp4',
  m4b: 'audio/mp4', ogg: 'audio/ogg', oga: 'audio/ogg', opus: 'audio/ogg',
  wav: 'audio/wav', aac: 'audio/aac', flac: 'audio/flac'
}))

export function chooseFiles() {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.multiple = true
    input.accept = [...types.keys(), 'lrc', 'elrc'].map(ext => '.' + ext).join(',')
    input.oncancel = () => resolve('[]')
    input.onchange = async () => {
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
        if (!file.size || !mime || !player.canPlayType(mime)) continue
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
        rows.push([id, name || 'Untitled', mime.startsWith('audio/'), ext === 'm4b', resumeKey])
      }
      for (const [stem, id] of songs) {
        if (id && sidecars.get(stem)) files.get(id).sidecar = sidecars.get(stem)
      }
      if (!input.files.length) return resolve('[]')
      if (!rows.length) reject(Error('No supported media'))
      else resolve(JSON.stringify(rows))
    }
    input.click()
  })
}

// The local lyric reader only gets the two user-selected blobs for this song.
export function lyricFiles(id) {
  const entry = files.get(id)
  if (!entry?.mime.startsWith('audio/')) return []
  return [entry.file, entry.sidecar]
}

export function openFile(id) {
  const entry = files.get(id)
  if (!entry) throw Error('Select the file again')
  // Force a media MIME type. Ignore the supplied extension's system association.
  const url = URL.createObjectURL(entry.file.slice(0, entry.file.size, entry.mime))
  globalThis.bluefinFileOpened?.(url, entry.file)
  return url
}

export function releaseFile(url) {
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
