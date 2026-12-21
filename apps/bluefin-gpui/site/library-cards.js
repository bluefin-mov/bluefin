import {providers, iiifPages, validManifest, libbyList, congressItem, kanopyEmbed, palaceRoutes, titleLink, browseCatalog, collections, directLink, request, scannedPages} from './library-access.js'
import {viewer} from './library-reader.js'

// A saved service is a shortcut, never evidence that a patron is signed in.
// Only the library or its licensed service can grant access, spend tickets,
// renew, return or cancel a hold. Keep those actions in its own UI.
export const services = {
  wellcome:['Wellcome Collection','https://wellcomecollection.org/', 'Search the London library’s public domain books and read original scans here.'],
  iiif:['IIIF digital edition','', 'Enter the public HTTPS address of a IIIF Presentation 2 or 3 manifest from the library.'],
  openlibrary:['Open Library', 'https://openlibrary.org/', 'Find a public edition and read it in the Internet Archive BookReader. Lending and restricted books stay with the provider.'],
  congress:['Library of Congress','https://www.loc.gov/', 'Explore early films, recordings, books and newspapers. Source records include rights and access information.'],
  catalog:['Library website or catalog', '', 'Sign in on the library website. Choose its digital collection or My Account for holds, loans and renewals.'],
  libby:['Libby · OverDrive', 'https://libbyapp.com/', 'Find your library, add your card and open Shelf. Manage Loan shows whether you can renew or place another hold.'],
  hoopla:['Hoopla', 'https://www.hoopladigital.com/', 'Sign in or register, select the library and validate your card. My Hoopla shows loans, holds and remaining borrows.'],
  kanopy:['Kanopy', 'https://www.kanopy.com/', 'Choose Find your library and verify your card. Sign in to Kanopy and check the tickets and viewing time before playing.'],
  palace:['The Palace Project', 'https://catalog.thepalaceproject.org/', 'Select your library in Palace and sign in. Borrow, place holds and return there. Open the Palace app to read or listen.'],
  cloud:['CloudLibrary', 'https://www.yourcloudlibrary.com/', 'Select your country, region and library. Sign in with your card, then check My Books or your library’s digital extras.'],
  borrowbox:['BorrowBox', 'https://www.borrowbox.com/', 'Select your library in BorrowBox, verify your membership and check My Loans or My Reserves.'],
  comics:['Comics Plus', 'https://comicsplusapp.com/', 'Follow your library’s Comics Plus link to sign in. Check which collection your card unlocks.'],
  freegal:['Freegal Music', 'https://www.freegalmusic.com/', 'Find your library and enter your card on its Freegal page. Check your streaming and download allowances separately.'],
  naxos:['Naxos Music Library', '', 'Use the Naxos link from your library’s digital resources. Sign in through the library and log out when finished.'],
  pressreader:['PressReader', 'https://www.pressreader.com/', 'Choose Sign in, then Library or Group. Select your library and verify your access. Check when remote access needs to be refreshed.'],
  flipster:['Flipster', '', 'Open Flipster from your library’s magazine collection. Follow its sign-in steps. Check the issue for offline expiry.'],
  biblioboard:['BiblioBoard', 'https://library.biblioboard.com/', 'Check your community collection. Your location or library may determine access.'],
  beamafilm:['Beamafilm', 'https://beamafilm.com/', 'Choose library access, find your institution and complete the card and account steps on Beamafilm.'],
  onleihe:['Onleihe', '', 'Open your library’s Onleihe page, choose your library and sign in. Check your loans and reservations there.'],
  ebiblio:['eBiblio', 'https://ebiblio.es/', 'Use your regional eBiblio website. Sign in with your library account to view loans and reservations.'],
  cantook:['Cantook · Prêtnumérique', 'https://www.pretnumerique.ca/', 'Sign in through your library’s digital lending website. Follow the instructions for your reader or audiobook app.'],
  nlb:['Singapore NLB eResources', 'https://eresources.nlb.gov.sg/', 'Use your myLibrary ID with the National Library Board. Check the access requirements for each resource.'],
  opds:['OPDS catalog or bookshelf', '', 'Use a public OPDS catalog address to browse. For a personal OPDS 2 shelf, sign in at your library and choose Sync or import.'],
  other:['Another digital service', '', 'Use your library’s official link and follow its instructions for access and circulation.']
}
export const portals = {
  CA0063:'https://www.lapl.org/digital-library/stream-music-movies-tv',
  CA0114:'https://sfpl.org/books-and-media/elibrary',
  IL0098:'https://www.chipublib.org/resources-types/ebook/',
  MA0035:'https://www.bpl.org/resources-types/downloadable-media/',
  NY0778:'https://www.nypl.org/',
  UT0048:'https://services.slcpl.org/ebooks',
  UT0049:'https://www.slcolibrary.org/what-we-have/digital-library',
  WA0064:'https://www.spl.org/books-and-media/movies-and-tv'
}
// Public entry points only. These help the patron select a site. Library
// membership, app availability and borrowing privileges still require sign-in.
const endpoints = {
  CA0063:{freegal:'https://lapl.freegalmusic.com/',hoopla:services.hoopla[1],kanopy:services.kanopy[1]},
  CA0114:{libby:'https://sfpl.org/books-and-media/ebook-collections',hoopla:services.hoopla[1]},
  IL0098:{libby:'https://chipublib.overdrive.com/'},
  MA0035:{libby:'https://bpl.overdrive.com/',kanopy:'https://boston.kanopy.com/'},
  NY0778:{libby:'https://nypl.overdrive.com/',cloud:services.cloud[1]},
  UT0048:{libby:'https://libbyapp.com/library/slcpl'},
  UT0049:{libby:'https://libbyapp.com/library/slco',hoopla:services.hoopla[1]},
  WA0064:{libby:'https://www.spl.org/books-and-media/books-and-ebooks/overdrive'}
}
export function serviceLinks(hit) {
  const links={...endpoints[hit.id]}
  if(portals[hit.id]) links.catalog=portals[hit.id]
  if(hit.palace && /^[A-Z]{2}[0-9]{4}$/.test(hit.id)) links.palace='https://catalog.thepalaceproject.org/'+hit.id
  return links
}
export const kinds = ['Books','Audiobooks','Movies','TV Shows','Music','Comics','Magazines','Newspapers','Courses','Games','Articles','Other']
export const access = {saved:'Saved title',loan:'Loan',hold:'On hold',ready:'Ready to claim',view:'Viewing window',pass:'Access pass',unlimited:'Library access',keep:'Download to keep'}
const labels = {loan:'Due',ready:'Claim by',view:'Watch by',pass:'Access until',hold:'Hold until'}
const key = 'bluefin.gpui.libraryCards.v1'
const limit = 500
const clean = (s,max=160) => typeof s === 'string' ? s.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g,' ').trim().slice(0,max) : ''
const fold = s => s.normalize('NFKD').replace(/\p{M}/gu,'').toLowerCase().replace(/[^\p{L}\p{N}]+/gu,' ')
const text = s => clean(s).toLowerCase().replace(/(^|[\s-])\p{L}/gu, c => c.toUpperCase())
const fail = message => { throw new Error(message) }
const now = () => Date.now()

const indexes = new WeakMap()
export function findLibraries(directory, term) {
  const words = fold(term).trim().split(/\s+/)
  if (words.join('').length < 2) return []
  if (!indexes.has(directory)) {
    indexes.set(directory,directory.map(([,state,name,city,zip,branches])=>[
      fold([name,city,state,zip].join(' ')),branches.map(b=>fold(b.join(' ')))
    ]))
  }
  const found=[], index=indexes.get(directory)
  const match=record=>words.every(word=>record.includes(word))
  for (let i=0;i<directory.length;i++) {
    const [system,branches]=index[i]
    const [id,state,name,city,zip,locations,palace=false]=directory[i]
    let branch
    if(!match(system)) {
      const extra=words.filter(w=>!system.includes(w))
      branch=locations[branches.findIndex(b=>extra.every(w=>b.includes(w)))]
      if (!branch) continue
    }
    const rank=branch?3:words.includes(zip)||system.startsWith(words.join(' '))?0:1
    found.push({id,rank,palace,name:text(name),place:branch ? text(branch[0])+' · '+text(branch[1])+', '+state : text(city)+', '+state+' '+zip})
  }
  return found.sort((a,b)=>a.rank-b.rank).slice(0,12)
}

// Never store a sign-in redirect, session link, card number or API token.
// A library homepage needs no user information, query string or fragment.
export function website(raw) {
  const bad = 'Enter a public HTTPS website without a sign-in code, query or fragment.'
  if (typeof raw !== 'string' || raw.length>512 || /[?#\\\s]/.test(raw)) fail(bad)
  let u
  try { u = new URL(raw) } catch { fail(bad) }
  if (u.protocol !== 'https:' || !u.hostname.includes('.') || u.port || u.username || u.password ||
      /(^|\.)(localhost|local|internal|lan|home|arpa)$|\.$|^[\d.]+$/i.test(u.hostname)) fail(bad)
  return u.href
}

function parsedDate(input) {
  if (input == null) return null
  if (typeof input !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d(:\d\d(\.\d+)?)?(Z|[+-]\d\d:\d\d)$/.test(input)
      || !Number.isFinite(Date.parse(input))) fail('A loan date is invalid or missing its time zone.')
  const day=input.slice(0,10)
  if (new Date(day+'T00:00Z').toISOString().slice(0,10)!==day || Number(input.slice(11,13))>=24)
    fail('A loan date is invalid.')
  return new Date(input).toISOString()
}

export function timing(item, at=now()) {
  const due = item.until ? Date.parse(item.until) : null
  const left = due == null ? Infinity : due - at
  const ended = left <= 0
  const position = item.state === 'hold' && item.position ? ' · #'+item.position : ''
  if (left === Infinity) return {ended:false,left,label:access[item.state]+position+(item.state==='loan'?' · Check due date':'')}
  const hours = Math.floor(left/3600000), minutes = Math.ceil(left/60000)
  const remaining = hours >= 24 ? Math.floor(hours/24)+'d '+hours%24+'h' :
    hours ? hours+'h '+Math.floor(left%3600000/60000)+'m' : minutes+'m'
  const label = ended ? (item.state === 'loan' ? 'Due date passed · Check library' : 'Window ended · Check library') :
    labels[item.state]+position+' · '+remaining+' left'
  return {ended,left,label}
}

export function category(pub) {
  const m=pub.metadata, types=[m['@type'],m.type].flat().map(s=>clean(s).split('/').pop().toLowerCase())
  const formats=[]
  function collect(link,depth=0) {
    if (depth>4) return
    formats.push(clean(link.type).toLowerCase().split(';')[0])
    for(const child of link.properties?.indirectAcquisition ?? link.child ?? []) collect(child,depth+1)
  }
  for (const link of pub.links) if (relations(link).some(r=>r.startsWith('http://opds-spec.org/acquisition'))) collect(link)
  for(const [type,kind] of Object.entries({
    audiobook:'Audiobooks',comicissue:'Comics',comicseries:'Comics',newspaper:'Newspapers',
    magazine:'Magazines',periodical:'Magazines',publicationissue:'Magazines',tvseries:'TV Shows',
    tvepisode:'TV Shows',movie:'Movies',videoobject:'Movies',course:'Courses',
    videogame:'Games',game:'Games',article:'Articles',scholarlyarticle:'Articles',
    musicalbum:'Music',musicrecording:'Music',audioobject:'Music'
  })) if (types.includes(type)) return kind
  if (formats.some(f=>f.includes('audiobook'))) return 'Audiobooks'
  if (formats.some(f=>f.startsWith('video/'))) return 'Movies'
  if (formats.some(f=>f.startsWith('audio/'))) return 'Music'
  if (formats.some(f=>/comicbook|cbz|cbr/.test(f))) return 'Comics'
  if (types.includes('book') || formats.some(f=>['application/epub+zip','application/pdf','text/plain'].includes(f))) return 'Books'
  return 'Other'
}

const shelfRel='http://opds-spec.org/shelf'
const acquire='http://opds-spec.org/acquisition'
const relations=link=>Array.isArray(link.rel)?link.rel.filter(r=>typeof r==='string'):[String(link.rel)]
const localized = value => typeof value === 'string' ? value : Object.values(value ?? {}).find(v=>typeof v==='string')
const invalidShelf='Choose a complete OPDS 2 bookshelf with loan or hold information.'
export async function parseShelf(feeds,inspect) {
  if (!Array.isArray(feeds) || !feeds.length) fail(invalidShelf)
  const result = new Map()
  for(const page of feeds) {
    if (!Array.isArray(page?.publications) || page.groups?.length || page.navigation?.length) fail(invalidShelf)
    for(const pub of page.publications) {
      const meta=pub?.metadata, title=clean(localized(meta?.title))
      if (!title || !Array.isArray(pub.links) || typeof meta.identifier!=='string' || !meta.identifier.trim()) fail(invalidShelf)
      const options=[]
      for(const link of pub.links) {
        const p=link.properties, availability=p?.availability
        if (!availability) continue
        const borrow=relations(link).includes(acquire+'/borrow')
        const loan=relations(link).includes(acquire)
        const state=borrow && availability.state==='reserved' ? 'hold' :
          borrow && availability.state==='ready' ? 'ready' :
          loan && availability.state==='available' ? 'loan' : null
        if (!state) continue
        const until=parsedDate(availability.until)
        const position=p.holds?.position
        options.push({state,until,position:Number.isSafeInteger(position)&&position>0 ? position : null})
      }
      if(!options.length || options.some(x=>x.state!==options[0].state)) fail(invalidShelf)
      // A format is not a second loan. Keep the earliest reported deadline.
      options.sort((a,b)=>(a.until?Date.parse(a.until):Infinity)-(b.until?Date.parse(b.until):Infinity))
      const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(meta.identifier))
      const id=Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,'0')).join('')
      if(result.has(id)) fail('The bookshelf contains duplicate records. Your previous list was kept.')
      const record={id,title,kind:category(pub),...options[0]}
      result.set(id,record)
      inspect?.(record,pub,page)
      if(result.size>limit) fail('This bookshelf is too large to sync safely.')
    }
  }
  const count=feeds[0]?.metadata?.numberOfItems
  if(count!=null && count!==result.size) fail('The bookshelf is incomplete. Your previous list was kept.')
  return [...result.values()]
}

async function readJSON(response) {
  const header=response.headers.get('content-type')?.split(';')[0].trim()
  if ([401,403].includes(response.status)) fail('Sign in again at the library, then refresh.')
  if (!response.ok || !['application/json','application/opds+json','application/opds-authentication+json'].includes(header)) fail(invalidShelf)
  const reader=response.body.getReader(), decoder=new TextDecoder('utf-8',{fatal:true})
  let size=0, data=''
  while (true) {
    const {done,value}=await reader.read()
    if (done) break
    if((size+=value.byteLength)>2097152) {await reader.cancel();fail('The bookshelf response is too large.')}
    data+=decoder.decode(value,{stream:true})
  }
  return JSON.parse(data+decoder.decode())
}

// Read-only sync for libraries that explicitly enable their patron web client.
// Discover the shelf anonymously. Never follow redirects or acquisition links.
export async function fetchShelf(portal, catalog, signal, send=fetch, inspect) {
  const origin=new URL(website(portal)).origin
  const trusted=href=>{
    const u=new URL(href)
    if(u.origin!==origin || u.username || u.password || u.hash || u.href.length>2048) fail('The bookshelf must stay on the library website.')
    return u.href
  }
  const get=async (url,credentials)=>readJSON(await send(trusted(url),{
    mode:'cors',cache:'no-store',redirect:'error',referrerPolicy:'no-referrer',credentials,signal,
    headers:{Accept:'application/opds+json, application/opds-authentication+json, application/json'}
  }))
  function link(doc,rel,base) {
    const match=doc.links?.find(l=>relations(l).includes(rel))
    if (!match) return null
    if (typeof match.href!=='string'||!match.href||match.templated) fail(invalidShelf)
    return trusted(new URL(match.href,base).href)
  }
  const root=await get(website(catalog),'omit')
  if (!root || typeof root!=='object') fail(invalidShelf)
  let next=link(root,shelfRel,catalog)
  if (!next) fail('This catalog does not advertise an OPDS 2 bookshelf.')
  const seen=new Set(), feeds=[], locations=new Map()
  while(next) {
    if (seen.has(next)||feeds.length>=10) fail('The library did not return a complete bookshelf.')
    seen.add(next)
    const feed=await get(next,'include')
    locations.set(feed,next)
    feeds.push(feed)
    next=link(feed,'next',next)
  }
  return parseShelf(feeds,inspect&&((record,pub,page)=>inspect(record,pub,locations.get(page))))
}

export function refreshedShelf(previous,incoming) {
  const known=previous.filter(i=>!i.manual)
  const indexed=new Map(incoming.map(i=>[i.id,i]))
  if(known.length!==incoming.length||indexed.size!==known.length)return null
  const items=[]
  for(const old of previous) {
    if(old.manual){items.push(old);continue}
    const current=indexed.get(old.id)
    if(!current||old.kind!==current.kind||old.title!==current.title||old.until&&!current.until)return null
    if(old.bookmark&&old.state==='loan'&&current.state==='loan'&&old.until===current.until)
      items.push({...current,bookmark:old.bookmark})
    else items.push(current)
  }
  return items
}

export function shelfRows(cards, at=now()) {
  const rows=[]
  for(const card of cards) for(const item of card.items) {
    const t=timing(item,at)
    if (t.ended || item.state==='hold' || item.state==='ready') continue
    rows.push([card.id+'.'+item.id,item.title,item.kind,card.library,services[card.service][0],t.label])
  }
  return rows
}

// Export only an opaque event identifier and the deadline, never reading
// history or provider identifiers. The calendar controls notification delivery.
export function reminder(serviceId,item,at=now()) {
  if(!validID(serviceId)||!validID(item.id)||!item.until||!Object.hasOwn(labels,item.state)) fail('Missing deadline.')
  const stamp=ms=>new Date(ms).toISOString().replace(/[-:]/g,'').replace(/\.\d+Z$/,'Z')
  const due=Date.parse(parsedDate(item.until))
  const alarm=due-at>86400000?'P1D':due-at>3600000?'PT1H':null
  return [
    'BEGIN:VCALENDAR','VERSION:2.0','PRODID:-//Bluefin//Library//EN','BEGIN:VEVENT',
    'UID:'+crypto.randomUUID()+'@bluefin.mov',
    'DTSTAMP:'+stamp(at),'DTSTART:'+stamp(due),'SUMMARY:Check library deadline',
    'CLASS:PRIVATE','TRANSP:TRANSPARENT',
    ...alarm?['BEGIN:VALARM','TRIGGER:-'+alarm,'ACTION:DISPLAY','DESCRIPTION:Check library deadline','END:VALARM']:[],
    'END:VEVENT','END:VCALENDAR',''
  ].join('\r\n')
}

const validID = id => typeof id==='string' && /^[a-f0-9-]{32,64}$/.test(id)
function validate(cards) {
  if (!Array.isArray(cards) || cards.length>48) fail('You can save up to 48 library services.')
  const ids=new Set()
  let count=0
  for(const c of cards) {
    if(!validID(c.id) || ids.has(c.id) || typeof c.service!=='string' || !Object.hasOwn(services,c.service) || !clean(c.library) ||
        website(c.portal)!==c.portal || !Array.isArray(c.items) ||
        (c.catalog!=null && new URL(website(c.catalog)).origin!==new URL(c.portal).origin)) fail('Invalid saved service.')
    ids.add(c.id)
    const seen=new Set()
    for(const item of c.items) {
      if(!validID(item.id) || seen.has(item.id) || !clean(item.title) || !kinds.includes(item.kind) ||
          !Object.hasOwn(access,item.state) || (item.until!=null && !parsedDate(item.until))) fail('Invalid saved loan.')
      if(item.titleLink&&titleLink(c,item.titleLink)!==item.titleLink) fail('Invalid provider link.')
      seen.add(item.id)
      if(++count>limit) fail('This profile can track up to 500 library items.')
    }
  }
  return cards
}

function element(tag, label, cls) {
  const node=document.createElement(tag)
  if (label!=null) node.textContent=label
  if (cls) node.className=cls
  return node
}
function action(label,click,cls) {
  const node=element('button',label,cls)
  node.type='button'
  node.onclick=click
  return node
}
function external(label,url) {
  return externalURL(label,website(url))
}
function externalURL(label,url) {
  const node=element('a',label+' ↗','primary')
  node.href=url
  node.target='_blank'
  node.rel='noopener noreferrer'
  return node
}
function field(parent,label,type,value='',placeholder='') {
  const wrap=element('label',label)
  const input=element('input')
  input.type=type
  input.value=value
  input.maxLength=type==='url'?512:160
  input.placeholder=placeholder
  input.autocomplete='off'
  input.spellcheck=false
  wrap.append(input)
  parent.append(wrap)
  return input
}
function select(parent,label,entries,value) {
  const wrap=element('label',label)
  const node=element('select')
  for(const [id,title] of entries) node.add(new Option(title,id))
  node.value=value
  wrap.append(node)
  parent.append(wrap)
  return node
}
const directoryURL = new URL('./libraries-us.json',import.meta.url)
let directory, loadingDirectory

export function libraryCards(bridge) {
  let launch,readerBack,fromShelf
  let cards, dialog, main, heading, status, revision=1, last='', generation=0, controller
  const read=()=>cards??=validate(JSON.parse(globalThis.bluefinPreferences.getItem(key)??'[]'))
  function save(next) {
    const data=JSON.stringify(validate(next))
    if (data.length>390000) fail('The loan list is too large for this profile.')
    globalThis.bluefinPreferences.setItem(key,data)
    cards=next
    revision++
  }
  const replace=updated=>save(cards.map(c=>c.id===updated.id?updated:c))
  function poll() {
    const stamp=revision+'-'+Math.floor(now()/60000)
    if (last===stamp) return ''
    last=stamp
    try {return JSON.stringify(shelfRows(read()))} catch {return '[]'}
  }
  function summary(){
    try {
      const items=read().flatMap(c=>c.items)
      const due=items.filter(i=>i.until).map(i=>timing(i)).sort((a,b)=>a.left-b.left)
      const next=due.find(t=>!t.ended)??due[0]
      return next?.label??(cards.length ? items.length+' tracked · Manage services' : 'Find a library, sign in and track loans')
    } catch {return 'Check saved library services'}
  }

  function show(label,back) {
    generation++
    controller?.abort()
    controller=null
    delete dialog.dataset.reader
    main.replaceChildren()
    status.textContent=''
    heading.textContent=label
    const nav=dialog.querySelector('header')
    nav.replaceChildren()
    if(back) nav.append(action('‹ Back',back))
    nav.append(heading,action('Done',()=>dialog.close()))
    if (dialog.open) heading.focus({preventScroll:true})
    main.scrollTop=0
  }
  const explain=message=>main.append(element('p',message))
  function attempt(fn){
    try {fn()} catch(e){status.textContent=e.message||'Could not save this change.'}
  }

  function home() {
    show('Library cards')
    if (globalThis.bluefinConnectStorage?.temporary) explain('This is a temporary profile. Closing this tab clears its library list.')
    if (!cards.length) {
      explain('Save the services your library offers. Sign in on the library or provider website. Your card number and PIN stay there.')
    }
    main.append(action('Add a library service',()=>setup(),'primary'))
    const browse=element('div',null,'library-discover')
    for(const service of ['openlibrary','congress','wellcome']) {
      const [name,portal]=services[service]
      const c=cards.find(c=>c.service===service)??{service,portal,library:name,items:[]}
      browse.append(action(name,()=>catalog(c,home)))
    }
    main.append(browse)
    const at=now()
    const all=cards.flatMap(c=>c.items.map(i=>[c,i])).sort((a,b)=>timing(a[1],at).left-timing(b[1],at).left)
    if (all.length) {
      const filter=select(main,'Show',[['','All items'],['holds','Holds and pickups'],...kinds.filter(k=>all.some(([,i])=>i.kind===k)).map(k=>[k,k])],'')
      const list=element('div',null,'card-list')
      filter.onchange=()=>{
        list.replaceChildren()
        for(const [c,i] of all) if (!filter.value || filter.value===i.kind ||
            (filter.value==='holds' && ['hold','ready'].includes(i.state))) list.append(itemButton(c,i,true))
        if(!list.childElementCount) list.append(element('p','Nothing here yet.'))
      }
      filter.onchange()
      main.append(list)
    }
    if(cards.length) main.append(element('h3','Library services'))
    for(const c of cards) {
      const b=action(services[c.service][0],()=>openService(c),'record')
      b.append(element('small',c.library+' · '+c.items.length+' tracked'))
      main.append(b)
    }
    if (cards.length) explain('Bluefin tracks dates in this profile. Removing an item here does not return it or sign you out at the library.')
  }

  function setup() {
    show('Add a service',home)
    const token=generation
    const form=element('form')
    main.append(form)
    const country=select(form,'Location',[['US','United States and territories'],['world','Another country']],'US')
    const directoryBox=element('div')
    form.append(directoryBox)
    const search=field(directoryBox,'Find a US library','search','','Name, branch, city or ZIP')
    const matches=element('div',null,'card-results')
    matches.setAttribute('aria-live','polite')
    directoryBox.append(matches)
    const library=field(form,'Library or branch name','text','','Enter any library worldwide')
    const provider=select(form,'Service',Object.entries(services).map(([id,[name]])=>[id,name]),'catalog')
    const address=field(form,'Official website','url','','https://…')
    const hint=element('p')
    const providerInfo=element('div')
    form.append(providerInfo)
    const submit=element('button','Save service','primary')
    submit.type='submit'
    form.append(hint,submit)
    let links={}, system
    function update() {
      const [,url,guide]=services[provider.value]
      address.value=links[provider.value]||url||links.catalog||''
      hint.textContent=guide
      providerInfo.replaceChildren()
      if (links.catalog && provider.value!=='catalog') providerInfo.append(external('Check your library’s digital collection',links.catalog))
    }
    function choose(hit) {
      system=hit?{id:hit.id,palace:hit.palace}:null
      links=hit?serviceLinks(hit):{}
      const selected=provider.value
      const known=Object.keys(links)
      provider.replaceChildren()
      for(const [ids,label] of [[known,'Library links'],[Object.keys(services).filter(k=>!links[k]),'Other services']]) {
        if(!ids.length) continue
        const group=element('optgroup')
        group.label=label
        for (const id of ids) group.append(new Option(services[id][0],id))
        provider.append(group)
      }
      provider.value=links.catalog?'catalog':known[0]??selected
      update()
    }
    provider.onchange=update
    library.oninput=()=>{if(Object.keys(links).length) choose(null)}
    country.onchange=()=>{
      directoryBox.hidden=country.value!=='US'
      search.value=library.value=''
      matches.replaceChildren()
      provider.value='catalog'
      choose(null)
    }
    search.oninput=async()=>{
      matches.replaceChildren()
      if(search.value.trim().length<2) return
      if(!directory) {
        matches.textContent='Loading the US directory…'
        try {
          loadingDirectory??=fetch(directoryURL,{credentials:'omit',referrerPolicy:'no-referrer',redirect:'error'})
            .then(r=>r.ok?r.json():Promise.reject())
          directory=await loadingDirectory
        } catch {
          loadingDirectory=undefined
          if (token!==generation || search.value.trim().length<2) return
          matches.textContent='Directory unavailable. Enter the library name below.'
          return
        }
      }
      if(token!==generation) return
      matches.replaceChildren()
      if(search.value.trim().length<2) return
      for (const hit of findLibraries(directory,search.value)) {
        const b=action(hit.name,()=>{
          library.value=hit.name
          choose(hit)
          matches.replaceChildren()
          search.value=''
          provider.focus()
        },'record')
        b.append(element('small',hit.place+(hit.palace?' · Palace catalog':'')))
        matches.append(b)
      }
      if(!matches.childElementCount) matches.textContent='No match. Enter a name below.'
    }
    update()
    explain('US names come from the 2024 IMLS survey. Palace links come from its public catalog. Confirm access with your library. Use public links only, never a sign-in code or PIN.')
    form.onsubmit=e=>{
      e.preventDefault()
      attempt(()=>{
        const c={id:crypto.randomUUID(),library:clean(library.value),portal:website(address.value.trim()),service:provider.value,items:[]}
        if(system&&links[c.service]===c.portal)c.system=system
        if(!c.library) fail('Choose a library or enter its name.')
        if(cards.some(old=>old.library===c.library && old.portal===c.portal && old.service===c.service)) fail('This service is already saved for that library.')
        save([...cards,c])
        detail(c)
      })
    }
  }

  function deadline(c,i) {
    const node=element('span',timing(i).label)
    node.dataset.deadline=c.id+'.'+i.id
    return node
  }
  function itemButton(c,i,library=false) {
    const button=action(i.title,()=>item(c,i),'record')
    button.append(element('small',i.kind+(library?' · '+c.library:'')),deadline(c,i))
    return button
  }
  async function cardOptions(c,route) {
    show('Library card options',()=>detail(c))
    const req=controller=new AbortController()
    const timeout=setTimeout(()=>req.abort(),15000)
    status.textContent='Checking public library links…'
    main.append(element('h3',c.library))
    try {
      const doc=await request(route.base+'authentication_document',req.signal,{max:1024*1024})
      if(controller!==req||req.signal.aborted)return
      const actions=new Map([['register','Get a library card'],['alternate','Visit library'],['help','Card help'],
        ['terms-of-service','Terms of use'],['privacy-policy','Privacy policy']])
      let count=0
      for(const [rel,label] of actions) {
        const link=doc.links?.find(l=>!l.templated&&[l.rel].flat().includes(rel))
        if(!link)continue
        let href
        try {href=website(link.href)} catch {continue}
        main.append(external(label+' · '+new URL(href).hostname,href))
        count++
      }
      status.textContent=''
      if(!count)explain('This library did not list online card options. Contact the library to apply.')
    } catch {
      if(controller===req)status.textContent='Card information is unavailable. Check with the library.'
    } finally {clearTimeout(timeout)}
  }

  // A library can change which patron a cookie represents. Never import a
  // different person's list on open. Refresh only known matching records and
  // require review when the set of books changes.
  async function openService(c) {
    detail(c)
    if(!c.catalog||c.refreshDates!==true)return
    const req=controller=new AbortController()
    const timeout=setTimeout(()=>req.abort(),20000)
    status.textContent='Updating loan dates and holds…'
    try {
      const incoming=await fetchShelf(c.portal,c.catalog,req.signal)
      if(controller!==req||req.signal.aborted)return
      const changes=refreshedShelf(c.items,incoming)
      if(!changes) {
        status.textContent='The bookshelf changed. Choose Refresh saved bookshelf to review it.'
        return
      }
      const next={...c,items:changes,synced:now()}
      replace(next)
      detail(next)
      status.textContent='Loan dates and holds updated.'
    } catch {
      if(controller===req)status.textContent='Your list is unchanged. Check your library sign-in and refresh.'
    } finally {clearTimeout(timeout)}
  }

  function detail(c) {
    show(services[c.service][0],home)
    main.append(element('h3',c.library))
    const route=c.service==='palace'&&palaceRoutes(c.portal)
    const policy=providers[c.service]
    if(policy) main.append(element('p',policy.kinds,'library-note'))
    if(route||['congress','openlibrary','wellcome','opds'].includes(c.service))
      main.append(action('Browse catalog',()=>catalog(c,()=>detail(c)),'primary'))
    if(c.service==='iiif') {
      const r={title:c.library,kind:'Books',page:c.portal,manifest:c.portal}
      const existing=c.items.find(i=>i.reference?.manifest===c.portal)
      if(!existing)main.append(action('Read digital edition',()=>openScan(c,r,()=>detail(c)),'primary'))
      else main.append(action('Read digital edition',()=>openScan(c,existing.reference,()=>detail(c),existing),'primary'))
      if(!existing&&bridge)main.append(action('Save to My Library',()=>attempt(()=>{
        const entry={id:crypto.randomUUID(),title:c.library,kind:'Books',state:'saved',manual:true,reference:{page:c.portal,manifest:c.portal}}
        const next={...c,items:[...c.items,entry]}
        replace(next)
        item(next,entry)
      })))
    }
    explain(services[c.service][2])
    if(route) {
      main.append(action('Library card options',()=>cardOptions(c,route)))
      main.append(external('Sign in at Palace',route.login),external('My loans and holds at Palace',route.loans))
    } else if(['congress','openlibrary','wellcome'].includes(c.service)) main.append(external('Visit '+services[c.service][0],services[c.service][1]))
    else main.append(external('Sign in or manage at '+new URL(c.portal).hostname,c.portal))
    if(policy) {
      explain(policy.help)
      explain('Your provider manages your sign-in and borrowing. Saving a link does not connect your account.')
    }
    if(c.service==='kanopy') main.append(action('Add a Kanopy film',()=>edit(c,undefined,{kind:'Movies'})))
    if(c.service==='libby') main.append(action('Import a Libby list',()=>libby(c)))
    if(c.synced) explain('Last bookshelf update · '+new Date(c.synced).toLocaleString())
    if(c.catalog) {
      main.append(action('Refresh saved bookshelf',()=>sync(c,true)))
      explain('Optional automatic updates check dates and holds with '+new URL(c.catalog).hostname+
        ' using its current sign-in when you open this service. You review any additions or removals.')
      main.append(action(c.refreshDates?'Stop automatic updates':'Update dates when I open this service',()=>attempt(()=>{
        const next={...c,refreshDates:!c.refreshDates}
        replace(next)
        openService(next)
      })))
    }
    main.append(action('Track a loan, hold or pass',()=>edit(c)))
    if(['opds','catalog','other'].includes(c.service)) main.append(action('Sync or import a bookshelf',()=>sync(c)))
    if(c.items.length) main.append(element('h3','Tracked items'))
    for(const i of [...c.items].sort((a,b)=>timing(a).left-timing(b).left)) main.append(itemButton(c,i))
    if(c.system&&/^[A-Z]{2}\d{4}$/.test(c.system.id)) {
      let first=true
      for(const [service,portal] of Object.entries(serviceLinks(c.system))) {
        if(service===c.service||cards.some(other=>other.library===c.library&&other.service===service&&other.portal===portal))continue
        if(first)main.append(element('h3','More from this library'))
        first=false
        main.append(action('Add '+services[service][0],()=>attempt(()=>{
          const next={service,portal,id:crypto.randomUUID(),library:c.library,system:c.system,items:[]}
          save([...cards,next])
          detail(next)
        })))
      }
    }
    main.append(action('Remove service',()=>{
      show('Remove service?',()=>detail(c))
      explain('This removes '+c.library+' · '+services[c.service][0]+' and its tracked items from Bluefin. Loans and provider sign-ins stay unchanged.')
      main.append(action('Remove from Bluefin',()=>attempt(()=>{save(cards.filter(old=>old!==c)); home()}),'danger'))
    },'danger'))
  }
  function item(c,i) {
    show('Library item',()=>detail(c))
    main.append(element('h3',i.title),deadline(c,i))
    if(i.until) explain(new Date(i.until).toLocaleString())
    if(i.state==='loan') explain('Check whether your library offers renewal or another hold. Follow its return instructions.')
    if(i.state==='ready') explain('Claim the hold with your library before the pickup deadline.')
    explain([i.kind,access[i.state],c.library,services[c.service][0]].join(' · '))
    if(!bridge&&i.bookmark?.position>0&&canUse(i)) {
      const n=i.bookmark.position
      explain(i.bookmark.unit==='page'?'Resume at page or section '+(n+1):'Resume at '+Math.floor(n/60)+':'+String(n%60).padStart(2,'0'))
    }
    if(i.reference) {
      const data=restoreReference(c,i)
      if(data) {
        accessButtons(c,data,()=>item(c,i),i)
        if(bridge&&!data.archive&&canUse(i)) {
          const open=main.querySelector('button.primary')
          if(open)open.dataset.libraryOpen='true'
        }
      }
    } else if(i.titleLink) {
      const url=titleLink(c,i.titleLink)
      if(c.service==='kanopy'&&kanopyEmbed(url)&&canUse(i)) {
        explain('Kanopy may ask you to sign in or allow pop-ups. Normal ticket costs apply when you watch.')
        main.append(action('Open Kanopy player',()=>present(i.title,()=>item(c,i),v=>v.frame(url,i.title,true),i),'primary'))
      }
      main.append(externalURL(providers[c.service].action,url))
    }
    if(c.catalog&&!i.manual&&canUse(i)) {
      main.append(action('Check library for reading or playback',()=>readLoan(c,i)))
    }
    if(canUse(i)&&(c.service==='freegal'&&i.state==='keep'||c.service==='borrowbox'&&i.state==='loan'&&i.until))
      localTracks(c,i)
    if(!i.reference) explain(i.manual ? 'You entered this record. Update it after you take action at the library.' :
      'From your last bookshelf update. Refresh it after you take action at the library.')
    main.append(external('Manage at '+new URL(c.portal).hostname,c.portal))
    if(i.until && !timing(i).ended) {
      main.append(action('Save calendar reminder',()=>{
        const url=URL.createObjectURL(new Blob([reminder(c.id,i)],{type:'text/calendar;charset=utf-8'}))
        const link=element('a')
        link.href=url
        link.download='library-reminder.ics'
        link.click()
        setTimeout(()=>URL.revokeObjectURL(url),60000)
      }))
      explain('The calendar file leaves out your title and library. Update your calendar separately if the deadline changes.')
    }
    if(i.manual) main.append(action('Update dates or status',()=>edit(c,i)))
    else if(!i.reference) main.append(action('Refresh bookshelf',()=>sync(c)))
    main.append(action('Stop tracking',()=>{
      show('Stop tracking?',()=>item(c,i))
      explain('Only remove this record from Bluefin. It may reappear on the next import. This does not return a loan or cancel a hold.')
      main.append(action('Remove from Bluefin',()=>attempt(()=>{
        const next={...c,items:c.items.filter(old=>old!==i)}
        replace(next)
        detail(next)
      }),'danger'))
    },'danger'))
  }

  function edit(c,i,preset={}) {
    show(i?'Update item':'Track an item',()=>i?item(c,i):detail(c))
    const form=element('form')
    main.append(form)
    const title=field(form,'Title','text',i?.title??preset.title)
    const policy=providers[c.service]
    let link
    if(policy&&!i?.reference) {
      link=field(form,c.service==='kanopy'?'Kanopy embed code or public link (optional)':'Public title link (optional)','text',i?.titleLink??preset.titleLink??'','https://…')
      link.maxLength=2500
      if(c.service==='kanopy') form.append(element('p',policy.help))
    }
    const kind=select(form,'Media type',kinds.map(k=>[k,k]),i?.kind??preset.kind??(c.service==='freegal'?'Music':c.service==='borrowbox'?'Audiobooks':'Books'))
    const state=select(form,'Access',Object.entries(access),i?.state??(preset.kind?'saved':c.service==='freegal'?'keep':'loan'))
    const d=i?.until && new Date(i.until)
    const due=field(form,'Deadline in your local time','datetime-local',d?new Date(+d-d.getTimezoneOffset()*60000).toISOString().slice(0,16):'')
    state.onchange=()=>{
      due.parentElement.hidden=!Object.hasOwn(labels,state.value)
      due.parentElement.firstChild.nodeValue=(labels[state.value]??'Deadline')+' · local time'+(state.value==='hold'?' (optional)':'')
    }
    state.onchange()
    const submit=element('button','Save item','primary')
    submit.type='submit'
    form.append(submit)
    form.onsubmit=e=>{
      e.preventDefault()
      attempt(()=>{
        if(!clean(title.value)) fail('Enter a title.')
        if(!due.parentElement.hidden && !due.value && state.value!=='hold') fail('Use the deadline from your library.')
        const entry={id:i?.id??crypto.randomUUID(),title:clean(title.value),kind:kind.value,state:state.value,manual:true,
          until:due.parentElement.hidden||!due.value?null:new Date(due.value).toISOString()}
        if(link?.value.trim()) entry.titleLink=titleLink(c,link.value.trim())
        if(i?.reference) entry.reference=i.reference
        if(i?.bookmark) entry.bookmark=i.bookmark
        const next={...c,items:[...c.items.filter(old=>old!==i),entry]}
        replace(next)
        item(next,entry)
      })
    }
    explain('Use the exact date and time shown by the provider. This does not change the library’s records.')
  }

  function canUse(i) {
    return !i||(!['hold','ready'].includes(i.state)&&!timing(i).ended)
  }

  // Back, Done, escape, and navigation all invalidate this operation. Never
  // render an old response into the current profile or leave media running.
  async function present(title,back,load,entry,source,record) {
    if(!canUse(entry)) {status.textContent='Check current access at the library.';return}
    show(title,back)
    dialog.dataset.reader='true'
    const session=controller=new AbortController()
    const {signal}=session
    // Store only a page index or time, never a loan URL, token or file.
    const resumable=entry&&(entry.reference?.collection||entry.reference?.manifest||entry.reference?.publication||!entry.manual)
    const remember=(unit,position)=>{
      if(!resumable||!canUse(entry)||!cards.some(c=>c.items.includes(entry))||
          !Number.isFinite(position)||position<0)return
      const old=entry.bookmark
      entry.bookmark=position>0?{unit,position:Math.floor(position)}:undefined
      try {save(cards)} catch {entry.bookmark=old}
    }
    const controls=viewer({main,signal,element,action,status,bookmark:resumable?entry.bookmark:null,remember})
    // The GPUI client owns its reader and transport. Only provider-hosted
    // frames stay inside this dialog. A standalone catalog can still preview.
    if(bridge&&source) {
      const saved=entry&&source.items?.includes(entry)
      const offer=(kind,payload)=>{
        if(signal.aborted||!dialog?.open||!canUse(entry)||launch)return
        const service=services[source.service][0]
        const credit=[source.library,service,record?.author,record?.info].filter((s,i,a)=>s&&a.indexOf(s)===i).join(' · ')
        if(!fromShelf&&(kind==='text'||kind==='scans'))readerBack=back
        launch=bridge.offer({...payload,title:payload.title||title,credit,kind,
          page:record?.page||source.portal,private:!!payload.files,
          id:saved?source.id+'.'+entry.id:null,until:entry?.until?Date.parse(entry.until):null})
        dialog.close()
      }
      const audioKind=(entry?.kind||record?.kind)==='Audiobooks'||source.service==='borrowbox'?'audiobook':'audio'
      controls.player=(url,audio)=>offer(audio?audioKind:'movie',{url})
      controls.tracks=files=>offer(audioKind,{files})
      controls.scans=(scans,name)=>offer('scans',{scans,title:name})
      controls.file=async blob=>{
        if(/^(audio|video)\//.test(blob.type))offer(blob.type.startsWith('audio/')?audioKind:'movie',{files:[blob]})
        else offer('text',{text:await bridge.libraryText(blob,signal)})
      }
    }
    const check=()=>{
      if(!signal.aborted&&!canUse(entry)) {
        session.abort()
        main.replaceChildren(element('p','The access window ended. Check with the library before continuing.'))
        status.textContent=''
      }
    }
    let timer
    if(entry?.until) {
      const arm=()=>{
        check()
        if(!signal.aborted)timer=setTimeout(arm,Math.min(60000,Math.max(1,timing(entry).left)))
      }
      arm()
      document.addEventListener('visibilitychange',check)
      signal.addEventListener('abort',()=>{
        clearTimeout(timer)
        document.removeEventListener('visibilitychange',check)
      },{once:true})
    }
    const timeout=setTimeout(()=>{
      if(signal.aborted)return
      session.abort()
      main.replaceChildren(element('p','The library took too long to respond. Go back to try again.'))
      status.textContent=''
    },45000)
    status.textContent='Opening…'
    try {
      await load(controls,signal)
      check()
      if(!signal.aborted)status.textContent=''
    } catch(e) {
      if(signal.aborted)return
      session.abort()
      status.textContent=''
      explain(e instanceof TypeError||e instanceof SyntaxError?'Unable to open this item. Check your access or open it at the source.':e.message)
    } finally {clearTimeout(timeout)}
  }

  function localTracks(c,i) {
    const input=field(main,'Listen to permitted MP3 files from this device','file')
    input.multiple=true
    input.accept='audio/mpeg,.mp3'
    input.onchange=()=>{
      const files=[...input.files]
      if(!files.length)return
      if(files.some(f=>!f.name.toLowerCase().endsWith('.mp3'))) {status.textContent='Choose MP3 files only.';return}
      let index=0
      const play=()=>present(i.title,()=>item(c,i),v=>{
        if(v.tracks)return v.tracks(files)
        const src=URL.createObjectURL(files[index])
        const audio=v.player(src,true)
        if(files.length>1) {
          const pick=select(main,'Track',files.map((f,n)=>[String(n),f.name]),String(index))
          pick.onchange=()=>{index=Number(pick.value);play()}
          audio.onended=()=>{if(index+1<files.length&&audio.isConnected){index++;play()}}
        }
        audio.play().catch(()=>{})
      },i,c)
      play()
    }
    explain('The files stay on your device. Bluefin keeps no copy.'+(c.service==='borrowbox'?' Delete loan files when the loan ends.':''))
  }

  function readLoan(c,i) {
    present(i.title,()=>item(c,i),async(v,signal)=>{
      // Only the fresh, authenticated response may supply a media URL. A
      // selected file, imported JSON or stale saved item never supplies it.
      const options=[]
      await fetchShelf(c.portal,c.catalog,signal,fetch,(record,pub,base)=>{
        if(record.id!==i.id||record.state!=='loan'||!record.until||timing(record).ended)return
        for(const link of pub.links) {
          const file=directLink(link,base,'loan')
          if(file) options.push({...file,until:record.until})
        }
      })
      if(signal.aborted)return
      const pick=options.find(f=>f.type==='application/epub+zip'||f.type==='text/plain'||document.createElement('video').canPlayType(f.type))
      if(!pick) throw Error('No supported direct loan was offered. Refresh the shelf or use your library’s licensed player.')
      if(pick.until!==i.until) throw Error('Your loan dates changed. Refresh the bookshelf first.')
      const blob=await request(pick.href,signal,{credentials:'include',type:pick.type,max:128*1024*1024})
      if(!timing(i).ended) await v.file(blob)
    },i,c)
  }

  function restoreReference(c,i) {
    const ref=i.reference
    if(c.service==='opds'&&/^[a-f0-9]{64}$/.test(ref.publication))
      return {publication:ref.publication,title:i.title,kind:i.kind}
    if(validManifest(c.service,c.portal,ref))return {manifest:ref.manifest,page:ref.page,title:i.title,kind:'Books'}
    if(c.service==='openlibrary'&&/^[\w-][\w.-]{1,159}$/.test(ref.archive)&&/^https:\/\/openlibrary\.org\/books\/OL\d+M$/.test(ref.page))
      return {title:i.title,archive:ref.archive,page:ref.page,kind:'Books'}
    if(c.service==='congress'&&Object.hasOwn(collections,ref.collection)&&/^https:\/\/www\.loc\.gov\/item\/[\w./-]+\/$/.test(ref.page))
      return {title:i.title,page:ref.page,kind:collections[ref.collection][1],collection:ref.collection,lookup:true}
    if(c.service==='palace'&&ref.page?.startsWith(palaceRoutes(c.portal)?.web+'/book/'))
      return {title:i.title,page:website(ref.page),kind:i.kind}
    return null
  }

  function openScan(c,r,back,entry) {
    if(!validManifest(c.service,c.portal,r))return
    present(entry?.title??r.title,back,async(v,signal)=>{
      const data=await request(r.manifest,signal,{max:12*1024*1024})
      if(signal.aborted)return
      const book=iiifPages(data,r.manifest)
      heading.textContent=book.title
      v.scans(book.pages,book.title)
      main.append(external(c.library+' · '+(book.rights.includes('/zero/')?'CC0':'Public Domain Mark'),book.rights))
      if(!bridge&&c.service==='iiif'&&!entry)main.append(action('Save to My Library',()=>attempt(()=>{
        const reference={page:c.portal,manifest:c.portal}
        const itemData={id:crypto.randomUUID(),title:book.title,kind:'Books',state:'saved',manual:true,reference}
        const next={...c,items:[...c.items,itemData]}
        replace(next)
        item(next,itemData)
      })))
    },entry,c,{...r,info:'Public domain · IIIF'})
  }

  function accessButtons(c,r,back,entry) {
    const go=fn=>present(r.title,back,fn,entry,c,r)
    if(canUse(entry)) {
      if(entry&&r.publication) {
        const play=['Movies','TV Shows','Music','Audiobooks'].includes(r.kind)
        main.append(action(play?'Play in Bluefin':'Read in Bluefin',()=>go(async(v,signal)=>{
          const data=await browseCatalog(c,signal,category)
          if(signal.aborted)return
          const record=data.records.find(item=>item.publication===r.publication&&item.title===r.title&&item.kind===r.kind)
          const file=record?.files?.find(f=>f.type==='application/epub+zip'||f.type==='text/plain'||document.createElement('video').canPlayType(f.type))
          if(!file)throw Error('This public edition is no longer available here. Check the original catalog.')
          if(/^(audio|video)\//.test(file.type))v.player(file.href,file.type.startsWith('audio'))
          else await v.file(await request(file.href,signal,{type:file.type,max:32*1024*1024}))
        }),'primary'))
      }
      if(r.manifest)main.append(action('Read in Bluefin',()=>openScan(c,r,back,entry),'primary'))
      if(r.archive) main.append(action('Read in Bluefin',()=>go(v=>{
        v.frame('https://archive.org/embed/'+r.archive,r.title)
        explain('Internet Archive BookReader · Access is controlled by the Internet Archive.')
      }),'primary'))
      if(r.lookup||r.media||r.scan) {
        const label=['Movies','Music'].includes(r.kind)?'Play in Bluefin':'Read in Bluefin'
        main.append(action(label,()=>go(async(v,signal)=>{
          const record=r.lookup?await congressItem(r,signal):r
          if(signal.aborted)return
          if(record.media) v.player(record.media,r.kind==='Music')
          else if(record.scan) {
            const pages=record.pages??await scannedPages(r.page,signal)
            if(!signal.aborted)v.scans(pages)
          } else throw Error('There is no longer an accessible file. Open the library’s copy.')
          if(!signal.aborted)explain('Library of Congress · '+collections[r.collection][0])
        }),'primary'))
      }
      for(const file of [...r.files??[],...r.previews??[]].slice(0,6)) {
        const verb=/^audio|^video/.test(file.type)?'Play':'Read'
        const label=verb+(file.sample?' sample':' in Bluefin')+' · '+file.type.split('/')[1].split('+')[0].toUpperCase()
        main.append(action(label,()=>go(async(v,signal)=>{
          if(/^(audio|video)\//.test(file.type))v.player(file.href,file.type.startsWith('audio'))
          else await v.file(await request(file.href,signal,{type:file.type,max:32*1024*1024}))
        }),'primary'))
      }
    }
    if(r.page)main.append(external(c.service==='palace'?'Borrow or place hold at Palace':'Open at '+services[c.service][0],r.page))
    if(r.previewPage)main.append(externalURL('Open publisher sample',r.previewPage))
  }

  function catalog(c,back,state={}) {
    show(services[c.service][0],back)
    const palace=c.service==='palace'
    const congress=c.service==='congress'
    const wellcome=c.service==='wellcome'
    const keyword=c.service==='openlibrary'||wellcome
    const form=element('form')
    main.append(form)
    const source=congress?select(form,'Collection',Object.entries(collections).map(([key,[name]])=>[key,name]),state.collection??Object.keys(collections)[0]):null
    const search=field(form,wellcome?'Search Wellcome books':keyword?'Search public editions':palace?'Search this Palace library':congress?'Search collection':'Filter titles on this page','search',state.term,'Title or author')
    const button=element('button',keyword?'Search':'Browse titles','primary')
    button.type='submit'
    form.append(button)
    const who=palace?new URL(palaceRoutes(c.portal).base).hostname:congress?'www.loc.gov':keyword?'openlibrary.org':new URL(c.portal).hostname
    const note=element('p',wellcome?'Searches go to Wellcome Collection. Open a public domain edition to read the scans.':keyword?'Searches go to Open Library. Reading opens the Internet Archive player here.':'Searches go to '+who+'. Your card details stay with the library.','library-note')
    main.append(note)
    const list=element('div',null,'card-list')
    main.append(list)
    function render() {
      list.replaceChildren()
      const {records,next,sections=[]}=state.data
      let shown=0
      const append=()=>{
        const end=Math.min(records.length,shown+24)
        for(;shown<end;shown++) {
          const r=records[shown]
          const b=action(r.title,()=>{
            if(b.isConnected)state.scroll=main.scrollTop
            state.shown=shown
            const ret=()=>catalog(c,back,state)
            show('Title details',ret)
            main.append(element('h3',r.title))
            explain([r.author,r.kind,r.group].filter(Boolean).join(' · '))
            if(r.info)explain(r.info)
            const current=()=>b.onclick()
            accessButtons(c,r,current)
            if(r.page||r.publication) {
              const old=c.items.find(i=>r.publication?i.reference?.publication===r.publication:i.reference?.page===r.page)
              if(old) main.append(action('View saved title',()=>item(c,old)))
              else main.append(action('Save to My Library',()=>attempt(()=>{
                const reference={page:r.page,archive:r.archive,collection:r.collection,manifest:r.manifest,publication:r.publication}
                const entry={id:crypto.randomUUID(),title:r.title,kind:r.kind,state:'saved',manual:true,reference}
                const saved={...c,id:c.id??crypto.randomUUID(),items:[...c.items,entry]}
                if(c.id)replace(saved)
                else save([...cards,saved])
                item(saved,entry)
              })))
            } else {
              main.append(external('Go to library',c.portal),action('Track this title',()=>edit(c,undefined,r)))
            }
          },'record')
          b.append(element('small',[r.kind,r.author].filter(Boolean).join(' · ')))
          if(r.info)b.append(element('span',r.info))
          list.append(b)
        }
      }
      for(const section of sections)list.append(action(section.name,()=>load({url:section.url,previous:state})))
      do {append()} while(shown<Math.min(state.shown??0,records.length))
      if(!records.length&&!sections.length) list.append(element('p','No matching titles on this page.'))
      if(shown<records.length) {
        const more=action('Show more titles',()=>{
          more.remove()
          append()
          if(shown<records.length)list.append(more)
        })
        list.append(more)
      }
      if(state.previous)list.append(action('Previous page',()=>catalog(c,back,state.previous)))
      if(next)list.append(action('Next page',()=>load({term:state.term,collection:state.collection,index:(state.index??1)+1,url:typeof next==='string'?next:undefined,previous:state})))
      if(state.scroll)main.scrollTop=state.scroll
    }
    async function load(options) {
      controller?.abort()
      const req=controller=new AbortController()
      const timeout=setTimeout(()=>req.abort(),30000)
      button.disabled=true
      status.textContent='Loading titles…'
      try {
        const data=await browseCatalog({...options,service:c.service,portal:c.portal},req.signal,category)
        if(controller!==req||req.signal.aborted)return
        status.textContent=''
        state={...options,data}
        // Bound the in-memory page history, including private search terms.
        let page=state
        for(let i=0;i<4&&page.previous;i++) page=page.previous
        delete page.previous
        main.scrollTop=0
        render()
      } catch(e) {
        if(controller===req)status.textContent=req.signal.aborted?'The catalog timed out. Try again.':
          e instanceof TypeError||e instanceof SyntaxError?'Could not read this catalog here. Try the original website.':e.message
      } finally {
        clearTimeout(timeout)
        if(controller===req)button.disabled=false
      }
    }
    form.onsubmit=e=>{e.preventDefault();load({term:search.value.trim(),collection:source?.value})}
    if(source)source.onchange=()=>{
      controller?.abort()
      controller=null
      button.disabled=false
      status.textContent=''
      list.replaceChildren()
    }
    if(state.data)render()
    else if(!keyword)load({collection:source?.value})
    main.append(external('Visit original catalog',keyword||congress?services[c.service][1]:c.portal))
  }

  function libby(c) {
    show('Import Libby titles',()=>detail(c))
    explain('In a Libby tag choose Actions → Export Tag → Spreadsheet → Titles. Review your list here before saving. No borrowing history, loan dates or account details are required.')
    const input=field(main,'Choose a CSV file','file')
    input.accept='.csv,.tsv,text/csv'
    const preview=element('div')
    main.append(preview)
    const token=generation
    input.onchange=async()=>{
      preview.replaceChildren()
      status.textContent=''
      const file=input.files[0]
      if(!file)return
      input.disabled=true
      try {
        if(file.size>2097152)fail('Choose a list smaller than 2 MB.')
        const rows=libbyList(await file.text())
        if(token!==generation)return
        const fresh=rows.filter(r=>!c.items.some(i=>r.titleLink&&r.titleLink===i.titleLink||r.title===i.title&&r.kind===i.kind))
        if(!fresh.length) {status.textContent='These titles are already saved.';return}
        preview.append(element('p','Save '+fresh.length+' titles as a reading list? No loans or holds will change.'))
        for(const r of fresh.slice(0,5))preview.append(element('p',r.title+' · '+r.kind))
        preview.append(action('Save list',()=>attempt(()=>{
          const added=fresh.map(r=>({...r,id:crypto.randomUUID(),state:'saved',manual:true}))
          const updated={...c,items:[...c.items,...added]}
          replace(updated)
          detail(updated)
        }),'primary'))
      }catch(e){if(token===generation)status.textContent=e.message}
      finally {input.disabled=false;input.value=''}
    }
  }


  function sync(c,refresh=false) {
    show('Update bookshelf',()=>detail(c))
    const token=generation
    explain('Only libraries with a compatible OPDS 2 bookshelf can sync here. Other services use Track an item. Sign in on the library site first.')
    const form=element('form')
    main.append(form)
    const input=field(form,'Library catalog address','url',c.catalog??'',new URL(c.portal).origin+'/…')
    const submit=element('button','Check bookshelf','primary')
    submit.type='submit'
    form.append(submit)
    explain('Checking sends a read request to '+new URL(c.portal).hostname+' using that site’s sign-in cookies, if allowed. Bluefin does not collect your card number or PIN.')
    const file=field(main,'Or choose a complete OPDS 2 bookshelf','file')
    file.accept='application/opds+json,application/json,.json'
    const preview=element('div',null,'card-list')
    main.append(preview)
    async function check(fileToRead) {
      controller?.abort()
      const request=controller=new AbortController()
      const timeout=setTimeout(()=>request.abort(),20000)
      preview.replaceChildren()
      status.textContent='Checking bookshelf…'
      submit.disabled=file.disabled=true
      try {
        let imported,catalog
        if(fileToRead) {
          if(fileToRead.size>2097152) fail('Choose a file smaller than 2 MB.')
          const page=JSON.parse(await fileToRead.text())
          if(page.links?.some(l=>relations(l).includes('next'))) fail('The file contains only part of your bookshelf.')
          imported=await parseShelf([page])
        } else {
          catalog=website(input.value.trim())
          imported=await fetchShelf(c.portal,catalog,request.signal)
          if(catalog===c.catalog) {
            const previous=new Map(c.items.filter(i=>!i.manual&&i.bookmark&&canUse(i)).map(i=>[i.id,i]))
            for(const i of imported) {
              const old=previous.get(i.id)
              if(old&&i.state==='loan'&&old.until===i.until)i.bookmark=old.bookmark
            }
          }
        }
        if(token!==generation || request!==controller) return
        if(request.signal.aborted) fail('Bookshelf check timed out.')
        status.textContent=''
        const manual=c.items.filter(i=>i.manual)
        preview.append(element('p','Replace the '+(c.items.length-manual.length)+' previously synced items with '+imported.length+' from this bookshelf? Your own entries will stay.'))
        for(const i of imported.slice(0,4)) preview.append(element('p',i.title+' · '+timing(i).label))
        preview.append(action('Update tracked items',()=>attempt(()=>{
          const next={...c,catalog,refreshDates:!!catalog&&catalog===c.catalog&&c.refreshDates===true,items:[...manual,...imported],synced:now()}
          replace(next)
          detail(next)
        }),'primary'))
        preview.scrollIntoView({block:'nearest'})
      } catch(e) {
        if(token===generation) status.textContent=e instanceof SyntaxError ? invalidShelf :
          e instanceof TypeError || request.signal.aborted ?
          'Cannot reach this bookshelf. Check the address, sign-in and web access. Your list is unchanged.' : e.message
      } finally {
        clearTimeout(timeout)
        if (token===generation) {
          submit.disabled=file.disabled=false
          file.value=''
        }
      }
    }
    form.onsubmit=e=>{e.preventDefault();check()}
    file.onchange=()=>{if(file.files.length) check(file.files[0])}
    if(refresh) check()
  }

  function open(focus='') {
    if(dialog) return Promise.resolve()
    const resume=focus==='return-from-reader'?readerBack:null
    readerBack=undefined
    if(focus==='return-from-reader'&&!resume)return Promise.resolve()
    fromShelf=!!focus&&!resume
    launch=undefined
    dialog=element('dialog')
    dialog.id='library-cards'
    dialog.setAttribute('aria-labelledby','cards-heading')
    heading=element('h2')
    heading.id='cards-heading'
    heading.tabIndex=-1
    status=element('p')
    status.setAttribute('role','status')
    main=element('div',null,'card-body')
    dialog.append(element('header'),main,status)
    document.body.append(dialog)
    for(const type of ['keydown','keyup','keypress','wheel']) dialog.addEventListener(type,event=>event.stopPropagation())
    try {
      const [cardId,itemId]=focus.split('.')
      const c=read().find(c=>c.id===cardId)
      const i=c?.items.find(i=>i.id===itemId)
      if(resume)resume()
      else if (i) item(c,i)
      else home()
    } catch {
      show('Library cards')
      explain('This profile’s library list could not be read. The saved information was left unchanged.')
    }
    function tick() {
      if(document.hidden || !cards) return
      const items=new Map(cards.flatMap(c=>c.items.map(i=>[c.id+'.'+i.id,i])))
      for(const label of main.querySelectorAll('[data-deadline]')) {
        const i=items.get(label.dataset.deadline)
        if(i) label.textContent=timing(i).label
      }
    }
    const retire=()=>{
      controller?.abort()
      dialog?.close()
    }
    window.addEventListener('bluefin-retire-media',retire)
    window.addEventListener('pagehide',retire)
    dialog.showModal()
    const timer=setInterval(tick,30000)
    document.addEventListener('visibilitychange',tick)
    return new Promise(resolve=>{
      // Opening a saved public title from a Bluefin media shelf counts as
      // the user's selection. Loans and external players keep their prompt.
      if(fromShelf&&bridge)main.querySelector('[data-library-open]')?.click()
      dialog.onclose=()=>{
        generation++
        controller?.abort()
        clearInterval(timer)
        window.removeEventListener('bluefin-retire-media',retire)
        window.removeEventListener('pagehide',retire)
        document.removeEventListener('visibilitychange',tick)
        dialog.remove()
        dialog=main=status=heading=controller=null
        last=''
        resolve(launch)
        launch=undefined
      }
    })
  }
  return {open,poll,summary}
}
