import { test } from 'node:test'
import assert from 'node:assert/strict'
import { chooseFiles, openFile, releaseFile } from '../site/files.js'
import { readLyrics } from '../site/lyrics.js'
import { fetchLyrics } from '../lyrics.js'

const file = (name, data = 'audio') => new File([data], name)
const line = '[00:01.25]Under the moon'
async function pick(...files) {
  const before = globalThis.document
  globalThis.document = {
    createElement(tag) {
      if (tag === 'video') return { canPlayType() { return 'maybe' } }
      return { files, click() { assert.match(this.accept, /\.lrc/); this.onchange() } }
    }
  }
  try {
    return JSON.parse(await chooseFiles()).map(([id]) => id)
  } finally {
    globalThis.document = before
  }
}
async function read(id) { return JSON.parse(await readLyrics(id)) }

test('local LRC is paired within one selection and never uses a filename as metadata', async () => {
  const [one, two] = await pick(file('Private Demo.LRC', '\uFEFF' + line),
    file('Private Demo.mp3'), file('Other.wav'))
  assert.deepEqual(await read(one), { lyrics:[line] })
  assert.deepEqual(await read(two), { lyrics:[] })
  const [later] = await pick(file('Private Demo.mp3'))
  assert.deepEqual(await read(later), { lyrics:[] })
  assert.deepEqual(await read('missing'), { lyrics:[] })
  const [utf16] = await pick(file('A.wav'), file('A.elrc', Buffer.from('\uFEFF' + line, 'utf16le')))
  assert.deepEqual(await read(utf16), { lyrics:[line] })
})

test('duplicate songs, conflicting or oversized sidecars and audiobooks are excluded', async () => {
  const ids = await pick(file('A.mp3'), file('A.wav'), file('A.lrc', line),
    file('B.flac'), file('B.lrc', line), file('B.elrc', line),
    file('C.mp3'), file('C.lrc', 'a'.repeat(131073)), file('D.m4b'), file('D.lrc', line))
  assert.equal(ids.length, 5)
  for (const id of ids) assert.deepEqual(await read(id), { lyrics:[] })
})

test('only the playing blob is reported and released to local playback', async () => {
  const song = file('A.mp3')
  const [id] = await pick(song, file('A.lrc', line))
  let opened, closed
  globalThis.bluefinFileOpened = (url, audio) => { opened = [url, audio] }
  globalThis.bluefinFileClosed = url => { closed = url }
  try {
    const url = openFile(id)
    assert.deepEqual(opened, [url, song])
    releaseFile(url)
    assert.equal(closed, url)
  } finally {
    delete globalThis.bluefinFileOpened
    delete globalThis.bluefinFileClosed
  }
})

const be = n => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b }
const concat = (...values) => Buffer.concat(values.map(v => typeof v === 'string' ? Buffer.from(v) : v))
const frame = (key, value) => concat(key, be(value.length), '\0\0', value)
function id3(...frames) {
  const data = concat(...frames)
  const size = Buffer.from([0, 0, data.length >> 7, data.length & 127])
  return concat('ID3\x03\0\0', size, data)
}
test('ID3 tags supply real artist and title, plain USLT, TXXX LRC and millisecond SYLT', async () => {
  const mp3 = id3(frame('TIT2', concat('\x03Offshore')), frame('TPE1', concat('\x03The Tides')),
    frame('USLT', concat('\x03eng\0Plain lyrics')), frame('TXXX', concat('\x03lyrics\0', line)),
    frame('SYLT', concat('\x03eng\x02\x01\0Sea\0', be(2250), 'Wind\0', be(90000))))
  const [song] = await pick(file('Private.mp3', mp3), file('Private.lrc', 'Other'))
  assert.deepEqual(await read(song), {
    title:'Offshore', artist:'The Tides',
    lyrics:['Other', 'Plain lyrics', line, '[0:02.250]Sea\n[1:30.000]Wind']
  })
  const [broken] = await pick(file('B.mp3', mp3.subarray(0, 12)), file('B.lrc', line))
  assert.deepEqual(await read(broken), { lyrics:[line] })
})

test('FLAC, Opus and M4A metadata keep actual timed text', async () => {
  const fields = ['ARTIST=Band', 'TITLE=Song', 'LYRICS=' + line]
  const comments = concat(be(0), be(fields.length).reverse(), ...fields.map(s => concat(be(s.length).reverse(), s)))
  const flac = concat('fLaC', be(0x84000000 + comments.length), comments)
  const opus = concat('OggS', Buffer.alloc(22), Buffer.from([2, 8, comments.length + 8]),
    'OpusHead', 'OpusTags', comments)
  const atom = (key, data) => concat(be(data.length + 8), Buffer.from(key, 'latin1'), data)
  const entry = (key, text) => atom(key, atom('data', concat(be(1), be(0), text)))
  const list = atom('ilst', concat(entry('©nam','Song'), entry('©ART','Band'), entry('©lyr',line)))
  const m4a = concat(atom('ftyp', be(0)), atom('mdat', Buffer.alloc(1024 * 1024)),
    atom('moov', atom('udta', atom('meta', concat(be(0), list)))))
  for (const id of await pick(file('A.flac', flac), file('B.opus', opus), file('C.m4a', m4a))) {
    assert.deepEqual(await read(id), { title:'Song', artist:'Band', lyrics:[line] })
  }
})

test('LRCLIB omits credentials and referrers, blocks redirects, bounds streamed data and handles misses', async t => {
  const endpoint = 'https://lrclib.net/api/get?track_name=Example'
  const get = (url = endpoint) => fetchLyrics(url, 8, new AbortController())
  let reply
  const mock = t.mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(url, endpoint)
    assert.equal(options.credentials, 'omit')
    assert.equal(options.referrerPolicy, 'no-referrer')
    assert.equal(options.redirect, 'error')
    assert.equal(options.cache, 'no-store')
    assert.deepEqual(options.headers, {
      Accept:'application/json', 'Lrclib-Client':'Bluefin/0.1.0 (https://bluefin.mov)'
    })
    return reply
  })
  await assert.rejects(get('https://example.invalid/?track_name=Example'))
  assert.equal(mock.mock.callCount(), 0)
  reply = Response.json({})
  assert.equal(new TextDecoder().decode(await get()), '{}')
  reply = new Response(null, {status:404})
  assert.equal(await get(), null)
  reply = new Response(null, {status:429, headers:{'Retry-After':'90'}})
  assert.equal(await get(), '90')
  reply = new Response('html', {status:200})
  await assert.rejects(get())
  reply = Response.json({text:'too long'})
  await assert.rejects(get())
  reply = Response.json({}, {headers:{'Content-Length':'9000'}})
  await assert.rejects(get())
})
