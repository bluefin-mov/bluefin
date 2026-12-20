import {test} from 'node:test'
import assert from 'node:assert/strict'
import {providerBytes, jpegText} from '../provider.js'

test('static catalog bounds streams and never sends credentials or follows redirects', async t => {
  const original = globalThis.location
  globalThis.location = new URL('https://bluefin.mov/')
  t.after(() => { if (original) globalThis.location = original; else delete globalThis.location })
  const signal = new AbortController().signal
  const mock = t.mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(url.href, 'https://public.example/cover')
    assert.equal(options.credentials, 'omit')
    assert.equal(options.redirect, 'error')
    assert.equal(options.mode, 'cors')
    assert.equal(options.referrerPolicy, 'no-referrer')
    return new Response(new Uint8Array([255, 216, 255]), {headers:{'content-type':'image/jpeg; charset=binary'}})
  })
  for (const url of ['http://public.example/cover','https://bluefin.mov/path','https://a@public.example/cover']) {
    await assert.rejects(providerBytes(url, 3, signal))
  }
  assert.equal(mock.mock.callCount(), 0)
  await assert.rejects(providerBytes('https://public.example/cover', 2, signal), /too large/)
  const [bytes, mime] = await providerBytes('https://public.example/cover', 3, signal)
  assert.equal(mime, 'image/jpeg')
  assert.equal(jpegText(bytes), '/9j/')
})

test('file saves stream a granted download, refuse redirects and keep credentials out of URLs', async t => {
  const { saveMedia } = await import('../provider.js')
  const previous = globalThis.window
  t.after(() => { if (previous) globalThis.window = previous; else delete globalThis.window })
  const writes = [], alerts = []
  globalThis.window = {
    alert: x => alerts.push(x),
    showSaveFilePicker: async () => ({
      createWritable: async () => new WritableStream({write(chunk) { writes.push(...chunk) }})
    })
  }
  const path = 'https://library.example/Items/00000000-0000-4000-8000-000000000001/Download'
  const read = t.mock.method(globalThis, 'fetch', async (url, opts) => {
    assert.equal(url.href, path)
    assert.equal(opts.credentials, 'omit')
    assert.equal(opts.redirect, 'error')
    assert.equal(opts.cache, 'no-store')
    assert.equal(opts.referrerPolicy, 'no-referrer')
    assert.equal(opts.headers.Authorization, 'synthetic')
    return new Response(Uint8Array.of(1, 2, 3))
  })
  for (const url of [path+'?secret=never', path.replace('https:', 'http:'), path.replace('Download', 'Stream')]) {
    await saveMedia(url, 'synthetic', 'file')
  }
  assert.equal(read.mock.callCount(), 0)
  await saveMedia(path, 'synthetic', 'file')
  assert.deepEqual(writes, [1,2,3])
  read.mock.mockImplementation(async () => new Response('forbidden',{status:403}))
  await saveMedia(path, 'synthetic', 'file')
  assert.deepEqual(writes,[1,2,3])
  assert.equal(alerts.length,4)
  window.showSaveFilePicker = async () => { throw new DOMException('cancel','AbortError') }
  await saveMedia(path, 'synthetic', 'file')
  assert.equal(alerts.length,4)
  assert.equal(read.mock.callCount(),2)
})

test('only an exact book route can fetch same-origin edition bytes', async t => {
  const original = globalThis.location
  globalThis.location = new URL('https://bluefin.mov/')
  t.after(() => { if (original) globalThis.location = original; else delete globalThis.location })
  const signal = new AbortController().signal
  const mock = t.mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(url.href, 'https://bluefin.mov/catalog/books/11')
    assert.equal(options.credentials, 'omit')
    assert.equal(options.redirect, 'error')
    assert.equal(options.referrerPolicy, 'no-referrer')
    return new Response('Alice', { headers: { 'Content-Type': 'text/plain; charset=utf-8' } })
  })
  const url = 'https://bluefin.mov/catalog/books/11'
  for (const suffix of ['?profile=1', '#fragment', '/cover', '%2f']) {
    await assert.rejects(providerBytes(url + suffix, 128, signal), /Invalid provider request/)
  }
  await assert.rejects(providerBytes(url, 128, signal, true), /Invalid provider request/)
  const [bytes, type] = await providerBytes(url, 128, signal)
  assert.equal(new TextDecoder().decode(bytes), 'Alice')
  assert.equal(type, 'text/plain')
  assert.equal(mock.mock.callCount(), 1)
})
