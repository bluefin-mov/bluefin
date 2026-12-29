import test from 'node:test'
import assert from 'node:assert/strict'
import {brotliCompressSync, brotliDecompressSync} from 'node:zlib'
import worker from './player.mjs'

const path = 'https://bluefin.mov/assets/0123456789abcdef01234567/bluefin.wasm.br.bin'
const wasm = Buffer.from([0,97,115,109,1,0,0,0])
test('serve precompressed bytes once, without forwarding caller headers',async()=>{
  for (const method of ['GET','HEAD']) {
    const request=new Request(path,{method,headers:{Authorization:'private',Cookie:'private',Range:'bytes=1-2'}})
    const r=await worker.fetch(request,{ASSETS:{fetch(upstream){
      assert.equal(upstream.url,path)
      assert.deepEqual([...upstream.headers],[['accept-encoding','identity']])
      return new Response(brotliCompressSync(wasm))
    }}})
    assert.equal(r.headers.get('Content-Encoding'),'br')
    assert.equal(r.headers.get('Content-Type'),'application/wasm')
    if (method==='GET') assert.deepEqual(brotliDecompressSync(Buffer.from(await r.arrayBuffer())),wasm)
    else assert.equal(r.body,null)
  }
})
test('reject alternate requests and unexpected origin encoding',async()=>{
  for(const req of [new Request(path+'?x=1'),new Request(path,{method:'POST'}),new Request(path.replace('0123','bad'))]){
    assert.equal((await worker.fetch(req,{})).status,404)
  }
  const r=await worker.fetch(new Request(path),{ASSETS:{fetch:()=>new Response('bad',{headers:{'Content-Encoding':'gzip'}})}})
  assert.equal(r.status,502)
})

test('desktop scores and the website share a neutral cache without leaking CORS', async t => {
  const url = 'https://bluefin.mov/catalog/scores/nfl'
  const desktop = 'http://localhost:48327'
  const scores = {until: Date.now() + 60000, matches: []}
  let cached, reads = 0
  const previous = Object.getOwnPropertyDescriptor(globalThis, 'caches')
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, 'caches', previous)
    else delete globalThis.caches
  })
  Object.defineProperty(globalThis, 'caches', {configurable: true, value: {default: {
    async match(key) {
      assert.equal(key.url, url)
      return cached?.clone()
    },
    async put(key, value) {
      assert.equal(key.url, url)
      cached = value
    }
  }}})
  const env = {SCORES: {getByName(league) {
    assert.equal(league, 'nfl')
    return {async read(name) {
      assert.equal(name, league)
      reads++
      return scores
    }}
  }}}
  for (const origin of [desktop, null, desktop, 'https://example.org']) {
    const headers = origin ? {Origin: origin, 'Sec-Fetch-Site': 'cross-site'} : {}
    const r = await worker.fetch(new Request(url, {headers}), env, {waitUntil() {}})
    assert.equal(r.headers.get('Access-Control-Allow-Origin'), origin === desktop ? desktop : null)
    if (origin && origin !== desktop) assert.equal(r.status, 403)
    else {
      assert.equal(r.headers.get('Vary'), 'Origin')
      assert.deepEqual(await r.json(), scores)
    }
  }
  assert.equal(cached.headers.has('Access-Control-Allow-Origin'), false)
  assert.equal(reads, 1)
})

test('standalone Remote serves HTML at the exact reviewed URL without forwarding browser state', async () => {
  for (const method of ['GET', 'HEAD']) {
    const request = new Request('https://bluefin.mov/remote.html', {method,
      headers: {Cookie: 'test=1', Authorization: 'test', Range: 'bytes=0-1'}})
    const page = await worker.fetch(request, {ASSETS: {fetch(upstream) {
      assert.equal(upstream.url, 'https://bluefin.mov/remote')
      assert.equal(upstream.method, 'GET')
      assert.equal(upstream.redirect, 'manual')
      assert.deepEqual([...upstream.headers], [])
      return new Response('<title>Remote</title>', {headers: {
        'Content-Type': 'text/html; charset=utf-8', 'Content-Security-Policy': "frame-ancestors 'none'"
      }})
    }}})
    assert.equal(page.status, 200)
    assert.equal(page.headers.get('Location'), null)
    assert.equal(page.headers.get('Content-Security-Policy'), "frame-ancestors 'none'")
    assert.equal(page.headers.get('Cache-Control'), 'public, no-cache')
    if (method === 'HEAD') assert.equal(page.body, null)
    else assert.equal(await page.text(), '<title>Remote</title>')
  }
})

test('standalone Remote rejects parameters, writes, redirects and non-HTML assets', async () => {
  const url = 'https://bluefin.mov/remote.html'
  for (const req of [new Request(url + '?device=1'), new Request(url, {method: 'POST'})]) {
    assert.equal((await worker.fetch(req, {})).status, 404)
  }
  for (const asset of [Response.redirect('https://other.example/'), new Response('text'),
    new Response(null, {status: 404}), new Response(null, {headers: {'Content-Type': 'text/html'}})]) {
    const page = await worker.fetch(new Request(url), {ASSETS: {fetch: () => asset}})
    assert.equal(page.status, asset.status === 404 ? 404 : 502)
    assert.equal(page.headers.get('Location'), null)
    assert.equal(page.body, null)
  }
})

test('MusicKit accepts a verified empty Worker stream and still rejects content and other origins', async()=>{
  const origin='https://bluefin.mov'
  const route=origin+'/catalog/apple-music/token'
  const post=(body, caller=origin, size='0')=>worker.fetch(new Request(route,{
    method:'POST',body,headers:{'Content-Length':size, Origin:caller}
  }),{})
  const empty=await post('')
  assert.equal(empty.status,503)
  assert.deepEqual(await empty.json(),{error:'apple_music_not_configured'})
  assert.equal(empty.headers.get('Cache-Control'),'no-store')
  assert.equal((await post('','https://other.example')).status,403)
  assert.equal((await post('x')).status,404)
  assert.equal((await post('x',origin,'1')).status,404)
})

const association = 'https://bluefin.mov/.well-known/apple-app-site-association'
const ios = 'ABCDE12345.mov.bluefin.app'
const mac = 'ABCDE12345.mov.bluefin.app.mac'
function identity(...apps) {
  return {BLUEFIN_REMOTE_WEB_CREDENTIALS:{webcredentials:{apps}}}
}
test('serve only verified release webcredentials on the exact Apple endpoint', async () => {
  const env = identity(ios, mac)
  env.BLUEFIN_REMOTE_WEB_CREDENTIALS.other = true
  const expected = JSON.stringify(identity(ios,mac).BLUEFIN_REMOTE_WEB_CREDENTIALS)
  for (const method of ['GET','HEAD']) {
    const reply = await worker.fetch(new Request(association, {method,
      headers:{Authorization:'test',Cookie:'test',Range:'bytes=0-1'}}),env)
    assert.equal(reply.status,200)
    assert.equal(reply.headers.get('Content-Type'),'application/json')
    assert.equal(reply.headers.get('Content-Length'),String(expected.length))
    assert.equal(reply.headers.get('Location'),null)
    assert.equal(reply.headers.get('Set-Cookie'),null)
    assert.equal(await reply.text(),method === 'GET' ? expected : '')
  }
})
test('deny unconfigured, incomplete, wildcard and unrelated Apple identities', async () => {
  for (const env of [{},identity(),identity(mac),identity(ios,ios),identity(mac,mac),
    identity(ios,mac,ios),identity(ios,mac+'\n'),identity(ios,'*.mov.bluefin.app.mac'),
    identity(ios,mac+'.other'),identity(ios, [mac]),identity(ios,null)]) {
    const reply = await worker.fetch(new Request(association),env)
    assert.equal(reply.status,404)
    assert.equal(reply.headers.get('Cache-Control'),'no-store')
  }
  for (const req of [new Request(association+'?apps=test'),new Request(association+'?'),
    new Request(association,{method:'POST'}),new Request(association.replace('https:', 'http:')),
    new Request(association.replace('bluefin.mov','example.org'))]) {
    assert.equal((await worker.fetch(req,identity(ios,mac))).status,404)
  }
})
