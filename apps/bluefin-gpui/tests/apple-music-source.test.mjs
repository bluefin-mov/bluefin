import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {webcrypto} from 'node:crypto'
import {appleMusicToken} from '../site/apple-music-token.mjs'
const source=readFileSync(new URL('../site/apple-music.js',import.meta.url),'utf8')
const {createAppleMusicSource}=await import('data:text/javascript;base64,'+Buffer.from(source).toString('base64'))
const origin='https://music.example'
const request=(headers={Origin:origin},method='POST')=>new Request(origin+'/catalog/apple-music/token',{method,headers})
test('developer token endpoint fails closed without configuration and rejects other origins',async()=>{
  assert.equal((await appleMusicToken(request())).status,503)
  assert.equal((await appleMusicToken(request({Origin:'https://other.example'}))).status,403)
  assert.equal((await appleMusicToken(request({}))).status,403)
  assert.equal((await appleMusicToken(request({Origin:origin},'GET'))).status,404)
})
test('developer token signing is short-lived, origin-bound, uncached, and never returns the private key',async()=>{
  const pair=await webcrypto.subtle.generateKey({name:'ECDSA',namedCurve:'P-256'},true,['sign','verify'])
  const bytes=await webcrypto.subtle.exportKey('pkcs8',pair.privateKey)
  const pem='-----BEGIN PRIVATE KEY-----\n'+Buffer.from(bytes).toString('base64')+'\n-----END PRIVATE KEY-----'
  const env={APPLE_MUSIC_TEAM_ID:'TEAMID1234',APPLE_MUSIC_KEY_ID:'KEYID12345',APPLE_MUSIC_PRIVATE_KEY:pem,APPLE_MUSIC_ORIGINS:origin}
  const response=await appleMusicToken(request(),env,webcrypto,1700000000000)
  assert.equal(response.status,200)
  assert.equal(response.headers.get('cache-control'),'no-store')
  const body=await response.json(), [header,payload,signature]=body.developerToken.split('.')
  assert.deepEqual(JSON.parse(Buffer.from(header,'base64url')),{alg:'ES256',kid:'KEYID12345'})
  assert.deepEqual(JSON.parse(Buffer.from(payload,'base64url')),{iss:'TEAMID1234',iat:1700000000,exp:1700000900,origin:[origin]})
  assert.equal(body.expiresAt,1700000900)
  assert.equal(await webcrypto.subtle.verify({name:'ECDSA',hash:'SHA-256'},pair.publicKey,Buffer.from(signature,'base64url'),new TextEncoder().encode(header+'.'+payload)),true)
  assert.doesNotMatch(JSON.stringify(body),/PRIVATE KEY/)
})
function fixture() {
  let adapter
  const song={id:'42',type:'library-songs',attributes:{name:'Disposable song',artistName:'Disposable artist',playParams:{id:'42'},durationInMillis:123000}}
  const c={connected:true,ready:true,music:{isAuthorized:true},busy:false,problem:'',hasPlayback:false,query:'',source:'library',detailHistory:[],detail:null,
    sections:Object.fromEntries(['artists','albums','playlists','songs'].map(kind=>[kind,{rows:kind==='songs'?[song]:[],loaded:true,next:null,loading:false,error:''}])),
    bind(){},prepare:async()=>{},connect(){return Promise.resolve()},disconnect:async()=>{c.connected=false;c.music.isAuthorized=false},
    playItem:item=>{assert.equal(item,song);return Promise.resolve()},control:async()=>{},destroy:async()=>{},search:async()=>{},loadMore:async()=>{}}
  const api=createAppleMusicSource({browser:{},controllerFactory:a=>{adapter=a;return c},read:async()=>({ok:false,status:503})})
  return {api,c,adapter}
}
test('main-library rows are session-only opaque descriptors and disappear as soon as authorization ends',async()=>{
  const {api,c}=fixture()
  const rows=(await api.list({kind:'songs'})).rows
  assert.equal(rows[0].id,'appleMusic:library-songs:42')
  assert.equal(rows[0].title,'Disposable song')
  assert.equal(rows[0].playable,true)
  assert.doesNotMatch(JSON.stringify(rows),/token|playParams/)
  await api.play(rows[0].id)
  assert.throws(()=>api.play('appleMusic:songs:unseen'),/no longer available/)
  c.music.isAuthorized=false
  assert.deepEqual(api.snapshot().rows,[])
  await assert.rejects(api.list({kind:'songs'}),/Connect Apple Music/)
})
test('missing developer configuration produces useful setup text without a browser credential prompt',async()=>{
  const {api,adapter,c}=fixture()
  c.prepare=async()=>{try{await adapter.token()}catch{c.problem='Unavailable'}}
  const snapshot=await api.prepare()
  assert.match(snapshot.setup,/developer configuration/)
  assert.match(snapshot.setup,/No Apple account password or private key/)
})
test('connecting reads all library playlist pages once and stops on disconnect',async()=>{
  const {api,c}=fixture()
  const lists=c.sections.playlists
  lists.next='two'
  let calls=0
  c.loadMore=async kind=>{
    assert.equal(kind,'playlists')
    lists.rows.push({type:'library-playlists',id:String(++calls),attributes:{name:'List '+calls}})
    lists.next=calls===1?'three':null
  }
  await api.authorize()
  assert.deepEqual((await api.list({kind:'playlists'})).rows.map(row=>row.title),['List 1','List 2'])
  assert.equal(calls,2)
  lists.next='four'
  c.loadMore=async()=>{await api.disconnect();lists.next='five'}
  assert.deepEqual((await api.authorize()).rows,[])
})

test('MusicKit import uses ordered library metadata without forwarding IDs or starting playback',async()=>{
  const {api,c}=fixture()
  const track=c.sections.songs.rows[0]
  const list={type:'library-playlists',id:'p.123',attributes:{name:'Favorite Songs'}}
  const pages={
    '/v1/me/library/playlists':{data:[list],next:'/v1/me/library/playlists?offset=1'},
    '/v1/me/library/playlists?offset=1':{data:[list]},
    '/v1/me/library/playlists/p.123/tracks':{data:[track,{type:'music-videos'}],next:'/v1/me/library/playlists/p.123/tracks?offset=2'},
    '/v1/me/library/playlists/p.123/tracks?offset=2':{data:[track]},
    '/v1/me/library/songs':{data:[track]}
  }
  const calls=[],saved=[]
  c.music.api={music:async path=>{calls.push(path);return {data:pages[path]}}}
  await api.importLibrary(new AbortController().signal,list=>saved.push(list))
  assert.deepEqual(calls,Object.keys(pages))
  assert.deepEqual(saved.map(x=>[x.name,x.tracks.length,x.skipped]),[['Favorite Songs',2,1],['Apple Music saved songs',1,0]])
  assert.deepEqual(saved[0].tracks[0],saved[0].tracks[1])
  assert.equal(saved[0].tracks[0].title,'Disposable song')
  assert.doesNotMatch(JSON.stringify(saved),/library-songs|playParams|p\.123|https:|token|"id":/)
})

test('MusicKit import stops at account changes, cancellation, malformed or cross-resource next pages',async()=>{
  for(const scenario of ['swap','abort','disconnect','cross','cycle','other','oversized','malformed']) {
    const {api,c}=fixture(), abort=new AbortController()
    let calls=0
    c.music.api={music:async path=>{
      calls++
      if (scenario==='swap') api.bind('other')
      if (scenario==='abort') abort.abort()
      if (scenario==='disconnect') await api.disconnect()
      const next={cross:'https://elsewhere.example/v1/me/library/playlists',cycle:path,other:'/v1/me/library/songs'}[scenario]
      return {data:{data:scenario==='oversized'?Array(201).fill({}):scenario==='malformed'?null:[],next}}
    }}
    await assert.rejects(api.importLibrary(abort.signal,assert.fail))
    assert.equal(calls,1,scenario)
  }
})
