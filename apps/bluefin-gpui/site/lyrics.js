// Local-only reader. Never derive a provider signature from the filename,
// inspect another selection, or transfer the audio file across the wasm boundary.
import { lyricFiles } from './files.js'

const tagLimit = 1024 * 1024
const textLimit = 64 * 1024
const bytes = async (file, offset, size) => new Uint8Array(await file.slice(offset, offset + size).arrayBuffer())
const ascii = (data, pos, length) => String.fromCharCode(...data.subarray(pos, pos + length))
const number = (data, pos, little = false) => new DataView(data.buffer, data.byteOffset, data.byteLength).getUint32(pos, little)

function decode(data, encoding = 'utf-8') {
  if (data[0] === 0xff && data[1] === 0xfe) encoding = 'utf-16le'
  if (data[0] === 0xfe && data[1] === 0xff) encoding = 'utf-16be'
  return new TextDecoder(encoding, {fatal: true}).decode(data).replace(/\0+$/, '').trim()
}

function record(tags, key, value) {
  if (!value) return
  switch (key.toUpperCase()) {
    case 'TITLE': case 'ARTIST': case 'ALBUM':
      if (value.length <= 512) tags[key.toLowerCase()] ??= value
      break
    case 'LYRICS': case 'USLT': case 'SYNCEDLYRICS': case 'UNSYNCEDLYRICS':
      if (value.length <= textLimit && tags.lyrics.length < 5) tags.lyrics.push(value)
      break
  }
}

export async function readLyrics(id) {
  const [file, sidecar] = lyricFiles(id)
  const tags = {lyrics: []}
  if (sidecar) {
    try {
      record(tags, 'LYRICS', decode(new Uint8Array(await sidecar.arrayBuffer())))
    } catch { /* An unreadable sidecar must not hide embedded timing. */ }
  }
  if (file) {
    try {
      await embedded(file, tags)
    } catch { /* Invalid or unsupported tags leave the other sources available. */ }
  }
  return JSON.stringify(tags)
}

async function embedded(file, tags) {
  const data = await bytes(file, 0, Math.min(file.size, tagLimit))
  if (ascii(data, 0, 3) === 'ID3') id3(data, tags)
  if (ascii(data, 0, 4) === 'fLaC') flac(data, tags)
  if (ascii(data, 0, 4) === 'OggS') ogg(data, tags)
  if (ascii(data, 4, 4) === 'ftyp') await mp4(file, tags)
}

function syncSafe(data, pos) {
  let size = 0
  for (let i = 0; i < 4; i++) {
    const byte = data[pos + i]
    if (byte > 127) return 0
    size = size * 128 + byte
  }
  return size
}

function id3(data, tags) {
  const version = data[3]
  // Unknown compression, encryption, unsynchronisation and extended headers
  // are skipped rather than interpreting transformed data as text.
  if ((version !== 3 && version !== 4) || data[5] & 0xc0) return
  const end = Math.min(data.length, syncSafe(data, 6) + 10)
  let pos = 10
  for (let n = 0; pos + 10 <= end && n < 1024; n++) {
    const type = ascii(data, pos, 4)
    const length = version === 4 ? syncSafe(data, pos + 4) : number(data, pos + 4)
    const flags = data[pos + 9]
    pos += 10
    if (!length || pos + length > end) break
    const frame = data.subarray(pos, pos + length)
    pos += length
    if (flags || length > textLimit * 2 || frame[0] > 3) continue
    const encoding = ['latin1', 'utf-16le', 'utf-16be', 'utf-8'][frame[0]]
    const field = {TIT2:'TITLE', TPE1:'ARTIST', TALB:'ALBUM'}[type]
    if (field) {
      record(tags, field, decode(frame.subarray(1), encoding))
    } else if (type === 'TXXX' || type === 'USLT' || type === 'SYLT') {
      const step = encoding.startsWith('utf-16') ? 2 : 1
      let cursor = type === 'TXXX' ? 1 : type === 'USLT' ? 4 : 6
      const terminated = () => {
        const start = cursor
        while (cursor + step <= frame.length) {
          cursor += step
          if (!frame[cursor - step] && !frame[cursor - 1])
            return decode(frame.subarray(start, cursor - step), encoding)
        }
        throw Error('Unterminated text')
      }
      const description = terminated()
      if (type === 'SYLT') {
        // Accept only milliseconds and lyric content, not MPEG frame counts.
        if (frame[4] !== 2 || frame[5] !== 1) continue
        const rows = []
        while (cursor < frame.length && rows.length < 2000) {
          const text = terminated()
          const ms = number(frame, cursor)
          cursor += 4
          const seconds = String(Math.floor(ms / 1000) % 60).padStart(2, '0')
          const fraction = String(ms % 1000).padStart(3, '0')
          rows.push('[' + Math.floor(ms / 60000) + ':' + seconds + '.' + fraction + ']' + text)
        }
        if (cursor === frame.length) record(tags, 'LYRICS', rows.join('\n'))
      } else {
        const key = type === 'TXXX' ? description : 'LYRICS'
        if (/^(uslt|(?:un)?syncedlyrics|lyrics)$/i.test(key))
          record(tags, key, decode(frame.subarray(cursor), encoding))
      }
    }
  }
}

function comments(data, tags) {
  let pos = 4 + number(data, 0, true)
  const count = number(data, pos, true)
  pos += 4
  for (let i = 0; i < Math.min(1024, count); i++) {
    const size = number(data, pos, true)
    pos += 4
    if (pos + size > data.length) break
    if (size <= textLimit + 128) {
      const text = decode(data.subarray(pos, pos + size))
      const equal = text.indexOf('=')
      if (equal > 0) record(tags, text.slice(0, equal), text.slice(equal + 1).trim())
    }
    pos += size
  }
}

function flac(data, tags) {
  let pos = 4
  for (let n = 0; pos + 4 <= data.length && n < 128; n++) {
    const header = number(data, pos)
    const length = header & 0xffffff
    pos += 4
    if (pos + length > data.length) break
    if ((header >>> 24 & 127) === 4) return comments(data.subarray(pos, pos + length), tags)
    if (header >>> 31) break
    pos += length
  }
}

function ogg(data, tags) {
  // Vorbis/Opus comments are the second packet and can span several pages.
  const packet = new Uint8Array(data.length)
  let size = 0, packets = 0, pos = 0
  for (let n = 0; pos + 27 <= data.length && n < 128; n++) {
    if (ascii(data, pos, 4) !== 'OggS' || number(data, pos + 14) !== number(data, 14)) return
    const count = data[pos + 26]
    const table = pos + 27
    pos = table + count
    for (let i = 0; i < count; i++) {
      const length = data[table + i]
      if (pos + length > data.length) return
      packet.set(data.subarray(pos, pos + length), size)
      size += length
      pos += length
      if (length < 255) {
        if (++packets === 2) {
          if (ascii(packet, 0, 8) === 'OpusTags') comments(packet.subarray(8, size), tags)
          if (ascii(packet, 0, 7) === '\x03vorbis') comments(packet.subarray(7, size), tags)
          return
        }
        size = 0
      }
    }
  }
}

async function mp4(file, tags) {
  // Skip media and artwork by size. A moov box can follow the entire recording.
  let remaining = 192
  async function visit(start, end, path) {
    for (let pos = start; pos + 8 <= end && --remaining >= 0;) {
      const header = await bytes(file, pos, 16)
      const key = ascii(header, 4, 4)
      const size = number(header, 0)
      const body = pos + (size === 1 ? 16 : 8)
      const next = pos + (size === 1 ? number(header, 8) * 2 ** 32 + number(header, 12) : size)
      if (next < body || next > end) return
      if (path.length && key === path[0]) {
        await visit(body + (key === 'meta' ? 4 : 0), next, path.slice(1))
      } else if (!path.length) {
        const field = {'©lyr':'LYRICS', '©nam':'TITLE', '©ART':'ARTIST', '©alb':'ALBUM'}[key]
        if (field && next - body <= textLimit + 16 && next - body > 16) {
          const atom = await bytes(file, body, next - body)
          if (ascii(atom, 4, 4) === 'data' && number(atom, 0) === atom.length && number(atom, 8) === 1)
            record(tags, field, decode(atom.subarray(16)))
        }
      }
      pos = next
    }
  }
  await visit(0, file.size, ['moov', 'udta', 'meta', 'ilst'])
}
