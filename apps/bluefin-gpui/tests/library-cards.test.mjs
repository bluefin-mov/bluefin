import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {category, fetchShelf, findLibraries, kinds, parseShelf, portals, reminder, serviceLinks, services, shelfRows, timing, website} from '../site/library-cards.js'

const now=Date.parse('2026-06-01T15:00Z')
const origin='https://catalog.example.org'
const rel='http://opds-spec.org/acquisition'
const catalog={links:[{rel:'http://opds-spec.org/shelf',href:'/me'}]}
const identifiers=['313efd24-b125-4a82-abcd-394930103400','123efd24-b125-4a82-abcd-394930103400']
function book(state='available',until='2026-06-02T12:30-04:00',identifier='urn:example:a') {
  return {metadata:{identifier,title:{en:'On the shore'}},links:[
    {rel:[state==='available'?rel:rel+'/borrow'],type:'application/vnd.readium.lcp.license.v1.0+json',
      href:'https://private.example.org/license?sensitive=1',properties:{
        indirectAcquisition:[{type:'application/epub+zip'}],availability:{state,until},holds:{position:5}}}
  ]}
}
const feed=(...publications)=>({publications})
const respond=value=>Response.json(value)

test('US directory supports local system, branch, accent, city and ZIP lookup',()=>{
  const dir=JSON.parse(readFileSync(new URL('../site/libraries-us.json',import.meta.url)))
  assert.equal(dir.length,9249)
  assert.equal(dir.filter(entry=>entry[6]).length,868)
  const at=zip=>serviceLinks(findLibraries(dir,zip)[0])
  assert.equal(at('02116').palace,'https://catalog.thepalaceproject.org/MA0035')
  assert.equal(at('84111').libby,'https://libbyapp.com/library/slcpl')
  assert(!at('84111').palace)
  assert(!serviceLinks({id:'VT0194',palace:dir.find(r=>r[0]==='VT0194')[6]}).palace)
  assert.equal(new Set(dir.map(entry=>entry[0])).size,9249)
  for(const [id,href] of Object.entries(portals)) {
    assert(dir.some(r=>r[0]===id))
    assert.equal(website(href),href)
  }
  assert.equal(findLibraries(dir,'84111')[0].id,'UT0048')
  assert.equal(findLibraries(dir,'02116')[0].id,'MA0035')
  assert.equal(findLibraries(dir,'new york public')[0].id,'NY0778')
  assert.equal(findLibraries(dir,' salt lake   county ')[0].id,'UT0049')
  assert.match(findLibraries(dir,'los angeles echo park')[0].place,/Echo Park/)
  assert.equal(findLibraries(dir,'a').length,0)
  assert.equal(findLibraries([['ex','CA','José','City','99999',[]]],'jose').length,1)
  for(const [,url] of Object.values(services)) if(url) assert.equal(url,website(url))
})
test('reject credentials, redirect parameters, local addresses and non-HTTPS portals',()=>{
  for(const url of ['javascript:alert(1)','http://catalog.example.org','https://example.org?token=1','https://a.b/#code',
      'https://me:pass@public.example.org/','https://127.0.0.1','https://[::1]','https://0x7f000001','https://foo.home','https://a.local','https://local']) {
    assert.throws(()=>website(url))
  }
  assert.equal(website('https://public.example.org/catalog'),'https://public.example.org/catalog')
})
test('classify known media using metadata and nested acquisition formats, leave unknowns alone',()=>{
  const map={Book:'Books',Audiobook:'Audiobooks',TVEpisode:'TV Shows',Movie:'Movies',MusicAlbum:'Music',ComicIssue:'Comics',Periodical:'Magazines',Newspaper:'Newspapers',Course:'Courses',VideoGame:'Games',ScholarlyArticle:'Articles',Thing:'Other'}
  assert.deepEqual(new Set(Object.values(map)),new Set(kinds))
  for(const [type,kind] of Object.entries(map)) assert.equal(category({metadata:{'@type':'https://schema.org/'+type},links:[]}),kind)
  for(const [type,kind] of [['audio/mpeg','Music'],['video/mp4','Movies'],['application/audiobook+zip','Audiobooks'],['application/pdf','Books']]) {
    const p=book()
    p.links[0].properties.indirectAcquisition=[{type:'application/zip',child:[{type}]}]
    assert.equal(category(p),kind)
  }
})
test('loans, holds and pickups have different actions and unambiguous deadlines',async()=>{
  const [loan,hold,ready]=await parseShelf([feed(book(),book('reserved',null,'b'),book('ready','2026-06-01T15:20Z','c'))])
  assert.equal(loan.kind,'Books')
  assert.equal(loan.until,'2026-06-02T16:30:00.000Z')
  assert.match(timing(loan,now).label,/Due · 1d 1h left/)
  assert.equal(timing(hold,now).label,'On hold · #5')
  assert.match(timing(ready,now).label,/Claim by · 20m left/)
  assert.match(timing({state:'loan',until:null},now).label,/Check due date/)
  assert.match(timing(loan,Date.parse(loan.until)).label,/passed/)
  const cards=identifiers.map(id=>({id,service:'opds',library:'Library',items:[loan,hold,ready]}))
  const rows=shelfRows(cards,now)
  assert.equal(rows.length,2)
  assert.notEqual(rows[0][0],rows[1][0])
  assert.equal(shelfRows(cards,Date.parse(loan.until)).length,0)
  assert.doesNotMatch(JSON.stringify(cards),/private|sensitive|urn:example/)
})
test('mixed formats select earliest due time and invalid snapshots cannot replace a shelf',async()=>{
  const p=book()
  p.links.push(book('available','2026-06-01T16:00Z').links[0])
  assert.equal(timing((await parseShelf([feed(p)]))[0],now).left,3600000)
  for(const pages of [[],[{}],[feed(book('unavailable'))],[feed(book(),book())],
    [feed(book('available','2026-02-30T10:00Z'))],[feed(book('available','2026-06-02T08:30'))],
    [{...feed(book()),metadata:{numberOfItems:2}}],[{...feed(),groups:[{}]}]]) {
    await assert.rejects(parseShelf(pages))
  }
  assert.deepEqual(await parseShelf([feed()]),[])
})
test('read paged OPDS without following acquisition links, including credential and referrer controls',async()=>{
  const calls=[]
  const send=async (url,options)=>{
    calls.push([url,options.credentials])
    assert.equal(options.redirect,'error')
    assert.equal(options.referrerPolicy,'no-referrer')
    assert.equal(options.cache,'no-store')
    assert.equal(options.method??'GET','GET')
    return respond([catalog,{...feed(book()),metadata:{numberOfItems:2},links:[{rel:'next',href:'?page=2'}]},
      feed(book('ready',null,'b'))][calls.length-1])
  }
  const rows=await fetchShelf(origin,origin+'/catalog',undefined,send)
  assert.equal(rows.length,2)
  assert.deepEqual(calls,[[origin+'/catalog','omit'],[origin+'/me','include'],[origin+'/me?page=2','include']])
})
test('no credential forwarding, looping, silent signed-out clears or oversized responses',async()=>{
  const sync=async(...list)=>fetchShelf(origin,origin+'/catalog',undefined,async()=>list.shift())
  await assert.rejects(fetchShelf(origin,'https://another.example.org',undefined,()=>assert.fail()),/stay/)
  await assert.rejects(sync(respond({links:[{...catalog.links[0],href:'//another.example.org'}]})),/stay/)
  await assert.rejects(sync(respond(catalog),respond({...feed(),links:[{rel:'next',href:'/me'}]})),/complete/)
  await assert.rejects(sync(respond(catalog),new Response(null,{status:401})),/Sign in/)
  await assert.rejects(sync(respond(catalog),new Response('login page')),/complete/)
  await assert.rejects(sync(respond(catalog),respond({...feed(),noise:'a'.repeat(2097152)})),/too large/)
})
test('calendar reminders have a private notification and no reading history',()=>{
  const event=reminder(identifiers[0],{id:identifiers[1],title:'Secret',state:'loan',until:'2026-06-02T12:30-04:00'},now)
  assert.match(event,/DTSTART:20260602T163000Z/)
  assert.match(event,/TRIGGER:-P1D/)
  assert.match(event,/CLASS:PRIVATE/)
  assert.doesNotMatch(event,/Secret/)
  assert(event.split('\r\n').every(line=>line.length<=75))
})
