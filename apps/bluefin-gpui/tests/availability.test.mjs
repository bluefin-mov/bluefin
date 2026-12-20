import test from 'node:test'
import assert from 'node:assert/strict'
import { lookup } from '../site/availability.mjs'
const request = path => new Request('https://bluefin.mov/catalog/' + path, {headers:{authorization:'test',cookie:'test=1'}})
test('only an exact public title ID and market reach the watch index', async () => {
  for(const path of ['watch/tv/0/US','watch/tv/1/US?x=y','watch/tv/10/ZZ/evil','watch/movie/1/https%3A','watch/movie/1%2F2/US','watch/tv/1/us','watch/artist/12/US']) {
    let calls=0
    assert.equal((await lookup(request(path), () => { calls++ })).status,404)
    assert.equal(calls,0)
  }
  const urls=[]
  const r=await lookup(request('watch/movie/603/GB'), (url,init) => {
    urls.push(url)
    assert.equal(init.redirect,'manual')
    assert.deepEqual(Object.keys(init.headers).sort(),['Accept','User-Agent'])
    if(urls.length===1)return new Response(null,{status:302,headers:{location:'/movie/603-the-matrix/watch?locale=GB'}})
    return new Response('content',{headers:{'Content-Type':'text/html','set-cookie':'test=1'}})
  })
  assert.deepEqual(urls,['https://www.themoviedb.org/movie/603/watch?locale=GB','https://www.themoviedb.org/movie/603-the-matrix/watch?locale=GB'])
  assert.equal(r.headers.get('x-bluefin-page'),urls[1])
  assert.equal(r.headers.get('set-cookie'),null)
  assert.equal(r.headers.get('content-type'),'application/octet-stream')
  assert.equal(await r.text(),'content')
})
test('redirects cannot change provider, kind, title or country',async()=>{
  for(const location of ['https://example.com/tv/1/watch?locale=US','/movie/1/watch?locale=US','/tv/2/watch?locale=US','/tv/1/watch?locale=GB','/tv/1/watch?locale=US&locale=GB']){
    let count=0
    const r=await lookup(request('watch/tv/1/US'),()=>{count++;return new Response(null,{status:302,headers:{location}})})
    assert.equal(r.status,502)
    assert.equal(count,1)
  }
})
test('region replies are never shared or derived from client headers',async()=>{
  const req=request('country')
  assert.equal((await lookup(req)).status,404)
  req.cf={country:'CA'}
  const reply=await lookup(req)
  assert.equal(reply.headers.get('cache-control'),'no-store')
  assert.equal(await reply.text(),'CA')
})
test('artwork requests stay on the selected title and never forward viewer data', async () => {
  const urls = []
  const r = await lookup(request('art/tv/121'), (url, init) => {
    urls.push(url)
    assert.deepEqual(Object.keys(init.headers).sort(), ['Accept', 'User-Agent'])
    if (urls.length === 1) return new Response(null, { status: 302, headers: { location: '/tv/121-title/images/logos' } })
    return new Response('images', { headers: { 'Content-Type': 'text/html' } })
  })
  assert.equal(r.headers.get('x-bluefin-page'), 'https://www.themoviedb.org/tv/121-title/images/logos')
  assert.equal(await r.text(), 'images')
  for (const location of ['/tv/121/watch', '/movie/121/images/logos', '/tv/1210/images/logos']) {
    let count = 0
    const denied = await lookup(request('art/tv/121'), () => {
      count++
      return new Response(null, { status: 302, headers: { location } })
    })
    assert.equal(denied.status, 502)
    assert.equal(count, 1)
  }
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
  const req = request('books/1342')
  req.headers.set('Sec-Fetch-Site', 'cross-site')
  assert.equal((await lookup(req, read)).status, 403)
  assert.deepEqual(calls, [])
  const r = await lookup(request('books/11'), read)
  assert.equal(await r.text(), 'Chapter I')
  assert.equal(r.headers.get('Set-Cookie'), null)
  assert.equal(r.headers.get('Access-Control-Allow-Origin'), null)
  assert.equal(r.headers.get('Cache-Control'), 'no-store')
  req.headers.set('Origin', 'http://127.0.0.1:48327')
  const desktop = await lookup(req, read)
  assert.equal(desktop.headers.get('Access-Control-Allow-Origin'), 'http://127.0.0.1:48327')
  assert.equal(await desktop.text(), 'Chapter I')
  assert.deepEqual(calls, ['https://mirrors.xmission.com/gutenberg/1/11/11-0.txt',
    'https://mirrors.xmission.com/gutenberg/1/3/4/1342/1342-0.txt'])
})
test('the book transport rejects redirects, partial responses, HTML and oversized text', async () => {
  const load = (status, headers, body = 'abc') => lookup(request('books/11'), () =>
    new Response(body, { status, headers: { 'Content-Type': 'text/plain', ...headers } }))
  for (const args of [[206], [302], [200, {'Content-Range': 'bytes 0-2/4'}],
    [200, {'Content-Type':'text/html'}], [200, {'Content-Length':'4194305'}]]) {
    assert.equal((await load(...args)).status, 502)
  }
  const large = await load(200, {}, new Uint8Array(4194305))
  await assert.rejects(large.arrayBuffer(), /reader limit/)
})

test('book covers and thumbnails come from the selected edition with separate size limits', async () => {
  const urls = []
  const read = (url, init) => {
    urls.push(url)
    assert.equal(init.headers.Accept, 'image/jpeg')
    assert.equal(init.redirect, 'manual')
    assert.deepEqual(Object.keys(init.headers).sort(), ['Accept', 'User-Agent'])
    return new Response(new Uint8Array([255,216,255,217]), {headers:{'Content-Type':'image/jpeg'}})
  }
  for (const kind of ['cover','thumbnail']) {
    const get = fn => lookup(request('books/11/' + kind), fn)
    const r = await get(read)
    assert.equal(r.status, 200)
    assert.equal(r.headers.get('Content-Type'), 'image/jpeg')
    assert.equal(await r.arrayBuffer().then(b => b.byteLength), 4)
    assert.equal((await get(() => new Response('<html>'))).status, 502)
    const max = (kind === 'cover' ? 1024 : 256) * 1024
    assert.equal((await get(() => new Response('x', {headers:{'Content-Type':'image/jpeg','Content-Length':String(max+1)}}))).status,502)
  }
  for (const path of ['books/1211/cover','books/11/cover/bad','books/11/cover?image=x']) {
    assert.equal((await lookup(request(path),read)).status,404)
  }
  assert.deepEqual(urls,['https://www.gutenberg.org/files/11/11-h/images/cover.jpg','https://www.gutenberg.org/cache/epub/11/pg11.cover.medium.jpg'])
})
