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
    input.accept = Array.from(types.keys(), ext => '.' + ext).join(',')
    input.oncancel = () => resolve('[]')
    input.onchange = () => {
      const rows = []
      const player = document.createElement('video')
      for (const file of input.files) {
        const ext = file.name.split('.').pop().toLowerCase()
        const mime = types.get(ext)
        if (!file.size || !mime || !player.canPlayType(mime)) continue
        const id = crypto.randomUUID()
        files.set(id, { file, mime })
        const name = file.name.replace(/\.[^.]+$/, '').replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/g, '').trim()
        rows.push([id, name || 'Untitled', mime.startsWith('audio/'), ext === 'm4b'])
      }
      if (!input.files.length) return resolve('[]')
      if (!rows.length) reject(Error('No supported media'))
      else resolve(JSON.stringify(rows))
    }
    input.click()
  })
}

export function openFile(id) {
  const entry = files.get(id)
  if (!entry) throw Error('Select the file again')
  // Force a media MIME type. Ignore the supplied extension's system association.
  return URL.createObjectURL(entry.file.slice(0, entry.file.size, entry.mime))
}

export function releaseFile(url) {
  if (url.startsWith('blob:')) URL.revokeObjectURL(url)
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
