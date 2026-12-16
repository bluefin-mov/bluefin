import {test} from 'node:test'
import assert from 'node:assert/strict'
import {providerBytes, jpegText} from '../site/provider.js'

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
