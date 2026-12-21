import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {iiifPages,wellcome,validManifest,congress,directLink,kanopyEmbed,libbyList,openLibrary,palaceRoutes,providers,request,scannedPages,titleLink} from '../site/library-access.js'
import {services,refreshedShelf,fetchShelf,serviceLinks,shelfRows} from '../site/library-cards.js'

const portal='https://library.example.org/'
const rel='http://opds-spec.org/acquisition'
const until='2099-01-01T00:00:00Z'
const direct={href:'/title/1?temporary=1',type:'text/plain',rel,properties:{availability:{state:'available',until}}}

test('all services have an access policy or an integrated public catalog',()=>{
  for(const [key,[,url]] of Object.entries(services)) {
    if(['openlibrary','congress','wellcome'].includes(key))continue
    const service={service:key,portal:url||portal}
    assert(providers[key].help&&providers[key].action&&providers[key].kinds)
    const publicTitle=new URL('/book/1',service.portal).href
    assert.equal(titleLink(service,publicTitle),publicTitle)
    for(const link of ['https://bad.example.net/a','javascript:alert(1)',service.portal+'login',publicTitle+'?token=private',publicTitle+'#private'])assert.throws(()=>titleLink(service,link))
  }
  assert.equal(titleLink({service:'libby',portal},'https://libbyapp.com/library/books/title/123'),'https://libbyapp.com/library/books/title/123')
  assert.throws(()=>titleLink({service:'hoopla',portal},'https://www.hoopladigital.com.other.example/123'))
})

test('only approved, publisher-generated Kanopy player paths open as a frame',()=>{
  const good='https://library.kanopy.com/embed/123?v=20190405'
  assert.equal(kanopyEmbed('<iframe allow="encrypted-media" src="'+good+'" allowfullscreen></iframe>'),good)
  assert.equal(kanopyEmbed('https://www.kanopy.com/en/library/embed/video/123'),'https://www.kanopy.com/en/library/embed/video/123')
  for(const path of ['https://kanopy.com.other.example/embed/12','http://a.kanopy.com/embed/131','https://www.kanopy.com/a/video/12','https://account@kanopy.com/embed/123','https://example.org/embed/14',good+'&token=a','<img src=x>'])assert.equal(kanopyEmbed(path),null)
})

test('Palace web catalog IDs map to their matching state feeds only',()=>{
  const directory=JSON.parse(readFileSync(new URL('../site/libraries-us.json',import.meta.url)))
  for(const [id,state,,,,,palace] of directory)if(palace){
    const links=serviceLinks({id,palace})
    const routes=palaceRoutes(links.palace)
    assert.equal(routes.base,'https://'+state.toLowerCase()+'.thepalaceproject.org/'+id+'/')
    assert.equal(routes.loans,links.palace+'/loans')
  }
  for(const s of ['X','MA0035/../','MA0035?token=1','ma0035','MA0000/loans'])assert.equal(palaceRoutes('https://catalog.thepalaceproject.org/'+s),null)
})

test('spreadsheets import titles only and never spend a loan or import credentials',()=>{
  const titles=libbyList('\ufeffTitle,Author,Format,URL,Patron\r\n"A, ""B""",Jane,audiobook,https://libbyapp.com/title/5,private\r\nC,,Magazine,https://libbyapp.com/login?token=secret,private\r\nC,,Magazine,,\r\n')
  assert.deepEqual(titles,[{title:'A, "B"',kind:'Audiobooks',titleLink:'https://libbyapp.com/title/5'},{title:'C',kind:'Magazines',titleLink:''}])
  assert.throws(()=>libbyList('Patron,Count\nabc,3'))
  assert.throws(()=>libbyList('Title,Author\n"invalid'))
  assert.equal(libbyList('Title\tType\nPage\tBook')[0].kind,'Books')
})

test('public catalogs are separate from authenticated and licensed acquisitions',()=>{
  assert.equal(directLink(direct,portal),null)
  for(const sub of ['borrow','subscribe','buy','preview'])assert.equal(directLink({...direct,rel:rel+'/'+sub},portal),null)
  for(const sub of ['open-access','sample'])assert.ok(directLink({...direct,rel:rel+'/'+sub},portal))
  assert.ok(directLink(direct,portal,'loan'))
  for(const change of [{href:'//example.org/a'},{href:'data:text/plain,a'},{href:'https://pw@library.example.org/file'},{templated:true},{type:'application/vnd.readium.lcp.license.v1.0+json'},
    {properties:{...direct.properties,indirectAcquisition:[{type:'audio/mpeg'}]}},{properties:{...direct.properties,encrypted:true}},{properties:{availability:{state:'available'}}},
    {properties:{availability:{state:'available',until:'2000-01-01T00:00Z'}}},{properties:{availability:{state:'reserved',until}}}])
    assert.equal(directLink({...direct,...change},portal,'loan'),null)
})

test('live links stay ephemeral even after inspecting a valid private shelf',async()=>{
  const shelf={publications:[{metadata:{identifier:'urn:example:1',title:'Title'},links:[direct]}]}
  const send=async url=>Response.json(url===portal?{links:[{rel:'http://opds-spec.org/shelf',href:'/me/shelf'}]}:shelf)
  let media
  const items=await fetchShelf(portal,portal,undefined,send,(_,pub,base)=>{media=directLink(pub.links[0],base,'loan')})
  assert.equal(media.href,portal+'title/1?temporary=1')
  assert.doesNotMatch(JSON.stringify([items,shelfRows([{items,service:'opds',library:'Test',id:'test'}])]),/temporary|urn:|https:/)
  for(const [type,size] of [['text/html',5],['text/plain',500]]) {
    await assert.rejects(request(media.href,undefined,{type:'text/plain',max:32,send:async()=>new Response('x'.repeat(size),{headers:{'content-type':type}})}))
  }
})

test('only public editions can offer the hosted BookReader',()=>{
  const records=openLibrary({docs:['borrowable','printdisabled','public'].map(ebook_access=>({title:'Book',editions:{docs:[{ebook_access,ia:['abc123'],key:'/books/OL100M'}]}}))}).records
  assert.equal(records.length,1)
  assert.equal(records[0].archive,'abc123')
  assert.equal(records[0].page,'https://openlibrary.org/books/OL100M')
})

test('Library of Congress requires unrestricted, eligible, original assets',async()=>{
  const media='https://tile.loc.gov/streaming-services/example/default.mp3'
  const page='https://www.loc.gov/item/123/'
  const row={id:page,title:'Test',date:'1919',access_restricted:false,resources:[{media}]}
  const results=[row,{...row,access_restricted:true},{...row,date:'2020'},{...row,resources:[{media:'https://elsewhere.example/sound.mp3'}]}]
  assert.deepEqual(congress({results},'national-jukebox').records.map(r=>r.media),[media,null,null,null])
  await assert.rejects(scannedPages('https://other.example/123/'))
  const url='https://tile.loc.gov/image-services/iiif/abc/page.jpg'
  assert.deepEqual(await scannedPages(page,null,{resources:[{files:[[{url,mimetype:'image/jpeg',width:1300}]]}]}),[url])
})

test('automatic checks update known loans and holds without accepting new patron data',()=>{
  const own={id:'me',manual:true},loan={id:'x',title:'One',kind:'Books',state:'loan',until}
  const hold={id:'y',title:'Two',kind:'Music',state:'hold',position:1}
  const ready={...hold,state:'ready',until}
  const old=[own,loan,hold]
  assert.deepEqual(refreshedShelf(old,[ready,loan]),[own,loan,ready])
  for(const wrong of [[hold],[loan,loan],[{...loan,title:'Unknown'},hold],[{...loan,until:null},hold],
    [loan,{...hold,id:'other'}],[loan,hold,{...loan,id:'other'}]])assert.equal(refreshedShelf(old,wrong),null)
})

test('Wellcome matches access, method and public domain rights on the same location',()=>{
  const manifest='https://iiif.wellcomecollection.org/presentation/v2/b1234'
  const location={locationType:{id:'iiif-presentation'},url:manifest,license:{id:'pdm'},accessConditions:[{method:{id:'view-online'},status:{id:'open'}}]}
  const work={workType:{id:'a'},id:'ab12cd34',title:'A book',items:[{locations:[location]}]}
  const result=wellcome({results:[work]}).records[0]
  assert.equal(validManifest('wellcome','',result),true)
  assert.equal(validManifest('iiif',manifest,result),false)
  assert.equal(validManifest('wellcome','',{...result,manifest:manifest+'?token=x'}),false)
  for(const change of [{license:{id:'inc'}},{url:'https://other.example/test'},{accessConditions:[]},
      {accessConditions:[{method:{id:'view-online'},status:{id:'restricted'}}]}]) {
    assert.deepEqual(wellcome({results:[{...work,items:[{locations:[{...location,...change}]}]}]}).records,[])
  }
})

test('IIIF accepts simple public domain editions, rejects mixed rights, credentials and third-party images',()=>{
  const pageURL=portal+'image/one.jpg'
  const rights='http://creativecommons.org/publicdomain/mark/1.0/'
  const body={id:pageURL,type:'Image',format:'image/jpeg'}
  const image={motivation:'painting',body}
  const canvas={items:[{items:[image]}]}
  const manifest={type:'Manifest',rights,label:{en:['A book']},items:[canvas]}
  assert.deepEqual(iiifPages(manifest,portal).pages,[pageURL])
  const v2={'@type':'sc:Manifest',license:rights,sequences:[{canvases:[{images:[{motivation:'sc:painting',resource:{'@id':pageURL,'@type':'dctypes:Image',format:'image/jpeg'}}]}]}]}
  assert.deepEqual(iiifPages(v2,portal).pages,[pageURL])
  for(const change of [{rights:undefined},{rights:'http://rightsstatements.org/vocab/InC/1.0/'},
    {items:[{...canvas,rights:'other'}]},{requiredStatement:{label:'Credit'}},{service:[{type:'AuthCookieService1'}]}])
    assert.throws(()=>iiifPages({...manifest,...change},portal))
  for(const id of ['https://other.example/1.jpg',pageURL+'?secret=x','data:image/png;base64,x','http://library.example.org/1.jpg']) {
    body.id=id
    assert.throws(()=>iiifPages(manifest,portal))
  }
})
