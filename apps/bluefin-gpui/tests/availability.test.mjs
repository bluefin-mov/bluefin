import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { lookup } from '../site/availability.mjs'
const launcher = readFileSync(new URL('../desktop/launcher.rs', import.meta.url), 'utf8')
const portableOrigin = new URL(launcher.match(/const HOME: &str = "([^"]+)"/)[1]).origin
const request = path => new Request('https://bluefin.mov/catalog/' + path, {headers:{authorization:'test',cookie:'test=1'}})
test('removed watch and image transports never fetch upstream', async () => {
  let requests=0
  for(const path of ['watch/movie/1/GB','watch/tv/1/US','art/movie/5','art/tv/121','books/11/cover','books/11/thumbnail','books/100/thumbnail']){
    assert.equal((await lookup(request(path),()=>requests++)).status,404)
  }
  assert.equal(requests,0)
})
test('region replies are never shared or derived from client headers',async()=>{
  const req=request('country')
  assert.equal((await lookup(req)).status,404)
  req.cf={country:'CA'}
  const reply=await lookup(req)
  assert.equal(reply.headers.get('cache-control'),'no-store')
  assert.equal(await reply.text(),'CA')
})
function usBook(id) {
  const req = request('books/' + id)
  req.cf = { country: 'US' }
  return req
}

test('book delivery requires an edge US decision even for portable and repeated requests', async () => {
  let reads = 0
  const read = () => { reads++; return new Response('text') }
  assert.equal((await lookup(usBook('65238'), read)).status, 200)
  for (const country of [undefined, null, '', 'XX', 'T1', 'GB', 'CA', 'us', 'US ']) {
    for (const origin of ['https://bluefin.mov', portableOrigin]) {
      const req = request('books/65238')
      req.headers.set('Origin', origin)
      req.headers.set('CF-IPCountry', 'US')
      req.headers.set('X-Country', 'US')
      if (country !== undefined) req.cf = {country}
      const response = await lookup(req, read)
      assert.equal(response.status, 403)
      assert.equal(response.headers.get('Cache-Control'), 'no-store')
      assert.equal(await response.text(), '')
    }
  }
  assert.equal(reads, 1)
})

test('the book transport accepts only catalog editions and keeps the profile private', async () => {
  const calls = []
  const read = (url, init) => {
    calls.push(url)
    assert.equal(init.redirect, 'manual')
    assert.deepEqual(Object.keys(init.headers).sort(), ['Accept', 'User-Agent'])
    return new Response('Chapter I', { headers: { 'Content-Type': 'text/plain; charset=UTF-8', 'Set-Cookie': 'test=1' } })
  }
  for (const path of ['books/011', 'books/11?x=1', 'books/11%2F42', 'books/11/other', 'books/100', 'books/12345']) {
    assert.equal((await lookup(request(path), read)).status, 404)
  }
  const req = usBook('1342')
  req.headers.set('Sec-Fetch-Site', 'cross-site')
  assert.equal((await lookup(req, read)).status, 403)
  assert.deepEqual(calls, [])
  const r = await lookup(usBook('11'), read)
  assert.equal(await r.text(), 'Chapter I')
  assert.equal(r.headers.get('Set-Cookie'), null)
  assert.equal(r.headers.get('Access-Control-Allow-Origin'), null)
  assert.equal(r.headers.get('Cache-Control'), 'no-store')
  for (const origin of ['http://localhost:48328', 'http://127.0.0.1:48327', 'https://other.example.org']) {
    req.headers.set('Origin', origin)
    assert.equal((await lookup(req, read)).status, 403)
  }
  req.headers.set('Origin', portableOrigin)
  const desktop = await lookup(req, read)
  assert.equal(desktop.headers.get('Access-Control-Allow-Origin'), portableOrigin)
  assert.equal(await desktop.text(), 'Chapter I')
  assert.deepEqual(calls, ['https://mirrors.xmission.com/gutenberg/1/11/11-0.txt',
    'https://mirrors.xmission.com/gutenberg/1/3/4/1342/1342-0.txt'])
})
test('the book transport rejects redirects, partial responses, HTML and oversized text', async () => {
  const load = (status, headers, body = 'abc') => lookup(usBook('11'), () =>
    new Response(body, { status, headers: { 'Content-Type': 'text/plain', ...headers } }))
  for (const args of [[206], [302], [200, {'Content-Range': 'bytes 0-2/4'}],
    [200, {'Content-Type':'text/html'}], [200, {'Content-Length':'4194305'}]]) {
    assert.equal((await load(...args)).status, 502)
  }
  const large = await load(200, {}, new Uint8Array(4194305))
  await assert.rejects(large.arrayBuffer(), /reader limit/)
})

