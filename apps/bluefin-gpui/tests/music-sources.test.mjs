import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import vm from 'node:vm'
const source=readFileSync(new URL('../music-panel.js',import.meta.url),'utf8')
const {readSpotifyPlaylists,readSpotifyTracks,authorizeSpotify}=await import('data:text/javascript;base64,'+Buffer.from(source).toString('base64'))
const song={type:'track',name:'A song',artists:[{name:'An artist'}],album:{name:'An album'},duration_ms:123000,external_ids:{isrc:'USAAA0000001'}}
function api(pages, calls=[]) {
  return async (url,options) => {
    calls.push({url,options})
    assert.equal(options.headers.Authorization,'Bearer disposable-test-token')
    assert.equal(options.credentials,'omit')
    assert.equal(options.redirect,'error')
    assert.equal(options.cache,'no-store')
    assert.equal(options.referrerPolicy,'no-referrer')
    assert.equal(new URL(url).origin,'https://api.spotify.com')
    const page=pages[new URL(url).pathname+new URL(url).search]
    assert.ok(page,'unexpected API path '+url)
    return {ok:true,json:async () => page}
  }
}
test('only owned playlists and personal Liked Songs are offered across pages',async () => {
  const calls=[]
  const result=await readSpotifyPlaylists('disposable-test-token',undefined,api({
    '/v1/me':{id:'self'},
    '/v1/me/playlists?limit=50':{items:[{id:'own',name:'My list',owner:{id:'self'}},{id:'editorial',name:'Daily',owner:{id:'spotify'}}],next:'https://api.spotify.com/v1/me/playlists?offset=50'},
    '/v1/me/playlists?offset=50':{items:[{id:'followed',name:'Other',owner:{id:'other'}},{id:'second',name:'Second',owner:{id:'self'}}],next:null}
  },calls))
  assert.deepEqual(result.map(p=>p.id),['liked','own','second'])
  assert.equal(result[1].url,'https://open.spotify.com/playlist/own')
  assert.equal(calls.length,3)
})
test('current and legacy item envelopes keep ordered song metadata and skip unsupported content',async () => {
  const bytes=await readSpotifyTracks({id:'own',name:'My mix'},'disposable-test-token',undefined,api({
    '/v1/playlists/own/items?limit=50':{items:[{item:song},{track:{...song,name:'Second'}},{item:{...song,type:'episode'}},{item:null},{item:{...song,is_local:true}}],next:null}
  }))
  const data=JSON.parse(new TextDecoder().decode(bytes))
  assert.deepEqual(data.tracks.map(t=>t.title),['A song','Second'])
  assert.deepEqual(data.tracks[0],{title:'A song',artists:['An artist'],album:'An album',isrc:'USAAA0000001',durationMs:123000})
  assert.equal(data.skipped,3)
  assert.doesNotMatch(new TextDecoder().decode(bytes),/disposable-test-token|spotify\.com|own/)
})
test('Liked Songs reads the saved-track endpoint without write access',async () => {
  const bytes=await readSpotifyTracks({id:'liked',name:'Liked Songs'},'disposable-test-token',undefined,api({
    '/v1/me/tracks?limit=50':{items:[{track:song}],next:null}
  }))
  assert.equal(JSON.parse(new TextDecoder().decode(bytes)).tracks.length,1)
})
test('oversized playlists, pagination cycles and off-origin pages fail without partial import or credential forwarding',async () => {
  await assert.rejects(readSpotifyTracks({id:'own',name:'Mix'},'disposable-test-token',undefined,api({
    '/v1/playlists/own/items?limit=50':{items:[{item:song}],total:3001}
  })),/3,000/)
  const calls=[]
  await assert.rejects(readSpotifyTracks({id:'own',name:'Mix'},'disposable-test-token',undefined,api({
    '/v1/playlists/own/items?limit=50':{items:[{item:song}],next:'https://unexpected.example/v1/steal'}
  },calls)),/invalid page/)
  assert.equal(calls.length,1)
  await assert.rejects(readSpotifyTracks({id:'own',name:'Mix'},'disposable-test-token',undefined,api({
    '/v1/playlists/own/items?limit=50':{items:[{item:song}],next:'/v1/playlists/own/items?limit=50'}
  })),/too many pages/)
})
test('service failures do not expose raw provider responses or require durable storage',async () => {
  for (const [status,pattern] of [[401,/expired/],[403,/registration/],[429,/limiting/],[500,/later/]]) {
    await assert.rejects(readSpotifyPlaylists('secret',undefined,async()=>({ok:false,status,json:assert.fail})),pattern)
  }
  await assert.rejects(readSpotifyTracks({id:'../bad',name:'bad'},'secret',undefined,assert.fail),/Choose/)
  assert.doesNotMatch(source,/\b(localStorage|sessionStorage|indexedDB|sendBeacon|XMLHttpRequest)\b/)
  assert.doesNotMatch(source,/user-library-modify|playlist-modify|client_secret/)
})
test('PKCE callback is state bound, uses BroadcastChannel after opener loss, and releases tokens on close',async t => {
  const previous={window:globalThis.window,location:globalThis.location,fetch:globalThis.fetch,BroadcastChannel:globalThis.BroadcastChannel}
  t.after(()=>Object.assign(globalThis,previous))
  let callbackChannel,closed=false,removed=false,body
  const popup={location:{set href(value) {
    const url=new URL(value)
    const state=url.searchParams.get('state')
    assert.equal(url.origin,'https://accounts.spotify.com')
    assert.equal(url.searchParams.get('code_challenge_method'),'S256')
    assert.equal(url.searchParams.get('scope'),'playlist-read-private user-library-read')
    queueMicrotask(()=> {
      callbackChannel.onmessage({data:{type:'bluefin-music-oauth',state:'wrong',code:'bad'}})
      callbackChannel.onmessage({data:{type:'bluefin-music-oauth',state,code:'single-use-code'}})
    })
  }},close(){closed=true}}
  globalThis.location={origin:'https://bluefin.example'}
  globalThis.window={open:()=>popup,addEventListener(){},removeEventListener(){removed=true}}
  globalThis.BroadcastChannel=class {constructor(name){assert.match(name,/bluefin-music-oauth-[A-Za-z0-9_-]{43}/);callbackChannel=this} close(){this.closed=true}}
  globalThis.fetch=async (url,options)=> {
    assert.equal(url,'https://accounts.spotify.com/api/token')
    body=options.body
    assert.equal(body.get('code'),'single-use-code')
    assert.equal(body.get('code_verifier').length,43)
    assert.equal(body.has('client_secret'),false)
    return {ok:true,json:async()=>({access_token:'memory-only',refresh_token:'discarded',token_type:'Bearer',scope:'playlist-read-private user-library-read'})}
  }
  assert.equal(await authorizeSpotify('a'.repeat(32),'https://bluefin.example/music-auth'),'memory-only')
  assert.equal(closed,true);assert.equal(removed,true);assert.equal(callbackChannel.closed,true)
  await assert.rejects(authorizeSpotify('a'.repeat(32),'https://other.example/music-auth'),/same-origin/)
})
test('callback scrubs code before handoff and rejects invalid state',()=> {
  const script=readFileSync(new URL('../site/music-auth.js',import.meta.url),'utf8')
  const order=[],status={},messages=[]
  const context={URLSearchParams,location:{search:'?state='+'s'.repeat(43)+'&code=one-time-code',pathname:'/music-auth',origin:'https://bluefin.example'},history:{replaceState(){order.push('scrub')}},document:{querySelector:()=>status},window:{opener:null,close(){}},setTimeout(){},BroadcastChannel:class {postMessage(data){order.push('message');messages.push(data)} close(){}}}
  vm.runInNewContext(script,context)
  assert.deepEqual(order,['scrub','message'])
  assert.equal(messages[0].code,'one-time-code')
  assert.match(status.textContent,/Return to Bluefin/)
  context.location.search='?state=bad&code=ignored';messages.length=0
  vm.runInNewContext('{'+script+'}',context)
  assert.equal(messages.length,0)
  assert.match(status.textContent,/No valid/)
})
test('callback packaging preserves no-store, origin isolation and script-only policy',()=> {
  const headers=readFileSync(new URL('../site/_headers',import.meta.url),'utf8')
  const pack=readFileSync(new URL('../site/package.mjs',import.meta.url),'utf8')
  const check=readFileSync(new URL('../site/check-release.py',import.meta.url),'utf8')
  for (const route of ['/music-auth','/music-auth.html','/music-auth.js']) {
    assert.ok(headers.includes(route+'\n  ! Cache-Control\n  Cache-Control: no-store'))
  }
  assert.match(headers,/Cross-Origin-Opener-Policy: same-origin/)
  assert.match(headers,/script-src 'self'; base-uri 'none'/)
  assert.ok(pack.includes("['music-auth.html', 'music-auth.js']"))
  assert.ok(check.includes('Stale OAuth callback'))
  assert.ok(check.includes('Cacheable OAuth callback'))
  const html=readFileSync(new URL('../site/music-auth.html',import.meta.url),'utf8')
  assert.match(html,/<meta name="referrer" content="no-referrer">/)
  assert.doesNotMatch(html,/https?:\/\/|<script[^>]*>[^<]+<\/script>/)
})
