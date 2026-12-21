import test from 'node:test'
import assert from 'node:assert/strict'
import { DatabaseSync } from 'node:sqlite'
import { readFileSync } from 'node:fs'
import { lookup } from '../site/availability.mjs'

const worker = readFileSync(new URL('../site/league-cache.mjs',import.meta.url),'utf8')
  .replace("import { DurableObject } from 'cloudflare:workers'",'class DurableObject {constructor(ctx) {this.ctx = ctx}}')
const {LeagueScores} = await import('data:text/javascript;base64,'+ Buffer.from(worker).toString('base64'))
const make = (name) => {
  const db = new DatabaseSync(':memory:')
  const sql = {exec(s,...args) {
    const stmt = db.prepare(s)
    if (s.startsWith('SELECT')) return {one: () => stmt.get()}
    stmt.run(...args)
  }}
  return () => new LeagueScores({id: {name},storage: {sql}})
}
test('no viewer fan-out, even after restart, and outages back off without losing the round', async t=>{
  let time=Date.UTC(2026,11,21,10), calls=0, healthy=true
  const game={leagueShortcut:'pl',leagueSeason:'2026',group:{groupOrderID:16},
    matchDateTimeUTC:new Date(time).toISOString(),matchIsFinished:false,team1:{teamName:'A'},team2:{teamName:'B'},
    lastUpdateDateTime:new Date(time).toISOString()}
  t.mock.method(Date,'now',()=>time)
  t.mock.method(globalThis,'fetch',async(url,options)=>{
    calls++
    assert.equal(options.redirect,'manual')
    assert.deepEqual(Object.keys(options.headers).sort(),['Accept','User-Agent'])
    if(!healthy) return new Response(null,{status:429})
    if(url.endsWith('/getlastchangedate/pl/2026/16'))return Response.json(game.lastUpdateDateTime)
    assert.equal(url,'https://api.openligadb.de/getmatchdata/pl')
    return Response.json([game])
  })
  const restart=make('pl')
  const obj=restart()
  assert.equal(await obj.read('del'),null)
  const rounds=await Promise.all(Array.from({length:100},()=>obj.read('pl')))
  assert.equal(calls,1)
  assert.ok(rounds.every(r=>r.active && r.matches[0].team1.teamName==='A'))
  const hit=await restart().read('pl')
  assert.equal(calls,1)
  time=hit.until+1
  const poll=await restart().read('pl')
  assert.equal(calls,2)
  assert.equal(poll.stale,undefined)
  healthy=false
  time=poll.until+1
  const stale=await restart().read('pl')
  assert.equal(stale.stale,true)
  assert.equal((await restart().read('pl')).until,stale.until)
  assert.equal(calls,3)
  time=stale.until+1
  assert.ok((await restart().read('pl')).until >= time+20*60000)
  time+=25*3600000
  assert.equal(await restart().read('pl'),null)
})
test('an idle round waits for kickoff, bad payloads stay out and browser requests use one public edge key', async t=>{
  let reads=0,stored,fetches=0
  const game={matchIsFinished:false,leagueShortcut:'bl1',team1:{teamName:'A'},team2:{teamName:'B'},
    matchDateTimeUTC:new Date(Date.now()+3600000).toISOString()}
  t.mock.method(globalThis,'fetch',async()=>{fetches++;return Response.json([game])})
  const obj=make('bl1')()
  const env={SCORES:{getByName(code){assert.equal(code,'bl1');reads++;return obj}}}
  const waits=[]
  const load=(s,site='same-origin')=>lookup(new Request('https://bluefin.mov/catalog/scores/'+s,
    {headers:{cookie:'private','sec-fetch-site':site}}),fetch,env,{waitUntil:p=>waits.push(p)})
  const previous=globalThis.caches
  t.after(()=>{globalThis.caches=previous})
  globalThis.caches={default:{match:async k=>stored?.key===k.url?stored.value:undefined,
    put: async(k,v)=>{assert.equal([...k.headers].length,0);stored={key:k.url,value:v}}}}
  assert.equal((await load('bl1?x=1')).status,404)
  assert.equal((await load('bl1','cross-site')).status,403)
  assert.equal((await load('unknown')).status,404)
  assert.equal(reads,0)
  const r=await load('bl1')
  assert.equal(r.status,200)
  assert.match(r.headers.get('cache-control'),/^public, max-age=3[56]\d\d$/)
  assert.equal((await r.json()).active,false)
  await Promise.all(waits)
  assert.equal((await load('bl1')).status,200)
  assert.equal(reads,1)
  assert.equal(fetches,1)
  assert.equal(await make('pl')().read('pl'),null)
})
test('country hint is coalesced, session-only and expires',async t=>{
  const provider=readFileSync(new URL('../provider.js',import.meta.url),'utf8')
  const {marketHint}=await import('data:text/javascript;base64,'+Buffer.from(provider).toString('base64'))
  let stored,calls=0,now=Date.now()
  const old=[globalThis.sessionStorage,globalThis.location]
  t.after(()=>{[globalThis.sessionStorage,globalThis.location]=old})
  globalThis.sessionStorage={getItem:()=>stored,setItem:(_,v)=>{stored=v}}
  globalThis.location={origin:'https://bluefin.mov'}
  t.mock.method(Date,'now',()=>now)
  t.mock.method(globalThis,'fetch',async()=>{calls++;return new Response('CA',{headers:{'Content-Type':'application/octet-stream'}})})
  await Promise.all(Array.from({length:100},marketHint))
  assert.equal(await marketHint(),'CA')
  assert.equal(calls,1)
  now+=31*60000
  await marketHint()
  assert.equal(calls,2)
})

test('tab switches reuse only unexpired public scores and never ignore cancellation', async t => {
  const source = readFileSync(new URL('../provider.js',import.meta.url),'utf8')
  const {providerBytes} = await import('data:text/javascript;base64,'+Buffer.from(source).toString('base64'))
  const origin = 'https://bluefin.mov', previous = globalThis.location
  t.after(()=>{globalThis.location=previous})
  globalThis.location={origin}
  let now = Date.UTC(2026,11,21), calls = 0
  t.mock.method(Date,'now',()=>now)
  t.mock.method(globalThis,'fetch',async()=>{
    calls++
    return Response.json({matches:[1]}, {headers: {Date: new Date(now).toUTCString(),
      Age:'60','Cache-Control':'public, max-age=75'}})
  })
  const c = new AbortController()
  const load = name => providerBytes(origin+'/catalog/'+name,1024,c.signal)
  const [body] = await load('scores/pl')
  body[0] = 0
  await load('scores/del')
  assert.equal((await load('scores/pl'))[0][0],123)
  assert.equal(calls,2)
  now += 16000
  await load('scores/pl')
  assert.equal(calls,3)
  await load('books/11')
  await load('books/11')
  assert.equal(calls,5)
  c.abort()
  await assert.rejects(load('scores/pl'),{name:'AbortError'})
  await assert.rejects(load('scores/other'))
  assert.equal(calls,5)
})
