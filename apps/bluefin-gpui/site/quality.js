// Inspect bounded portions of a file the viewer explicitly opened. Neither an
// extension nor the MIME assigned by the picker is evidence of the codec.
const four = (bytes, i) => String.fromCharCode(...bytes.subarray(i, i + 4))
const read = async (file, offset, size) => new Uint8Array(await file.slice(offset, offset + size).arrayBuffer())
const u32 = (b, i) => new DataView(b.buffer, b.byteOffset, b.length).getUint32(i)

function descriptor(bytes, pos, tag) {
  if (bytes[pos++] !== tag) return
  for (let i = 0, size = 0; i < 4 && pos < bytes.length; i++) {
    const n = bytes[pos++]
    size = 128 * size + (n & 127)
    if (!(n & 128)) return pos + size <= bytes.length ? bytes.subarray(pos, pos + size) : undefined
  }
}

function mp4Audio(sample) {
  // 'mp4a' alone may be MPEG Layer III, AAC or another object type.
  if (sample.length < 36 || sample[16] || sample[17]) return
  for (let i = 36; i + 12 <= sample.length;) {
    const n = u32(sample, i)
    if (n < 8 || n > sample.length - i) break
    if (four(sample, i + 4) === 'esds') {
      const es = descriptor(sample.subarray(i, i+n), 12, 3)
      if (!es || es.length < 4 || es[2] & 0xe0) break
      const config = descriptor(es, 3, 4)
      if (config?.[0] === 0x6b) return 'mp3'
      if (config?.[0] !== 0x40) break
      const audio = descriptor(config, 13, 5)
      const objectType = audio?.[0] >> 3
      if ([1,2,3,4,5,29].includes(objectType)) return 'mp4a.40.' + objectType
    }
    i += n
  }
}

// Walk only sample descriptions. Ignore ambiguous multitrack files until
// the player can identify the selected stream. Skip the entire mdat payload.
async function isoCodecs(file) {
  let budget = 128
  const video = [], audio = []
  async function boxes(start, end, depth) {
    const containers = ['moov','trak','mdia','minf','stbl','stsd']
    for (let i = start; i + 8 <= end && --budget >= 0;) {
      const header = await read(file, i, 16)
      const kind = four(header, 4)
      let n = u32(header, 0), skip = 8
      if (n === 1) {
        if (header.length < 16) return
        n = u32(header,8) * 4294967296 + u32(header,12)
        skip = 16
      }
      if (n < skip || n > end - i) return
      if (kind === containers[depth]) {
        if (kind !== 'stsd') await boxes(i+skip, i+n, depth+1)
        else if (n >= skip+16) {
          const d = await read(file, i+skip, Math.min(4096,n-skip))
          if (u32(d,4) !== 1 || u32(d,8) > n-skip-8) return
          const id = four(d,12)
          if (['avc1','avc3','hvc1','hev1','av01','vp09','vp08'].includes(id)) video.push(id)
          if (['mp4a','alac','Opus','fLaC','ac-3','ec-3'].includes(id))
            audio.push(id === 'mp4a' ? mp4Audio(d.subarray(8,8+u32(d,8))) : id.toLowerCase())
        }
      }
      i += n
    }
  }
  await boxes(0, file.size, 0)
  return {videoCodec:video.length === 1 ? video[0] : undefined,
    audioCodec:audio.length === 1 ? audio[0] : undefined}
}

export async function localQuality(file) {
  let b = await read(file, 0, 256)
  if (four(b, 4) === 'ftyp') return isoCodecs(file)
  if (four(b, 0).startsWith('ID3') && b.length >= 10 && !b.subarray(6,10).some(n => n > 127)) {
    const offset = b.subarray(6,10).reduce((a, v) => a * 128 + v, 0)
    b = await read(file, offset + 10, 256)
  }
  if (four(b, 0) === 'fLaC') return {audioCodec:'flac'}
  if (four(b, 0) === 'RIFF' && four(b,8) === 'WAVE' && four(b,12) === 'fmt ' && b[20] === 1 && b[21] === 0)
    return {audioCodec:'pcm'}
  if (b.length >= 4 && b[0] === 255 && (b[1] & 0xe6) === 0xe2 && (b[1] & 24) !== 8 && (b[2] & 12) !== 12 && b[2] < 240)
    return {audioCodec:'mp3'}
  if (b[0] === 255 && (b[1] & 0xf6) === 0xf0 && b.length >= 7 && ((b[2] >> 2) & 15) < 13)
    return {audioCodec:'aac'}
  if (four(b,0) === 'OggS') {
    const at = 27 + b[26]
    if (four(b,at) === 'Opus' && four(b,at+4) === 'Head') return {audioCodec:'opus'}
    if (b[at] === 1 && four(b,at+1) === 'vorb') return {audioCodec:'vorbis'}
  }
  return {}
}
