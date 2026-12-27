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
