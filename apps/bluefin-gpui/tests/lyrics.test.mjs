import { test } from 'node:test'
import assert from 'node:assert/strict'
import { chooseFiles, openFile, releaseFile, lyricFiles } from '../site/files.js'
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
// Parsing the selected blobs is covered by local_media in the Rust suite.
const sidecar = id => lyricFiles(id)[1]

test('local LRC is paired within one selection and never uses a filename as metadata', async () => {
  const [one, two] = await pick(file('Private Demo.LRC', '\uFEFF' + line),
    file('Private Demo.mp3'), file('Other.wav'))
  assert.equal(await sidecar(one).text(), line)
  assert.equal(sidecar(two), undefined)
  const [later] = await pick(file('Private Demo.mp3'))
  assert.equal(sidecar(later), undefined)
  assert.equal(sidecar('missing'), undefined)
  const [utf16] = await pick(file('A.wav'), file('A.elrc', Buffer.from('\uFEFF' + line, 'utf16le')))
  assert.equal(sidecar(utf16).name, 'A.elrc')
})

test('duplicate songs, conflicting or oversized sidecars and audiobooks are excluded', async () => {
  const ids = await pick(file('A.mp3'), file('A.wav'), file('A.lrc', line),
    file('B.flac'), file('B.lrc', line), file('B.elrc', line),
    file('C.mp3'), file('C.lrc', 'a'.repeat(131073)), file('D.m4b'), file('D.lrc', line))
  assert.equal(ids.length, 5)
  for (const id of ids) assert.equal(sidecar(id), undefined)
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
