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
