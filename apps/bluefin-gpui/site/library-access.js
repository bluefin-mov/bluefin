// Only provider-published entry points are eligible to open inside Bluefin.
// A saved page, a hold and a calendar deadline cannot authorize fulfillment.
export const providers = {
  iiif: {kinds:'Digitized books and documents',action:'Open at library',help:'Use the public IIIF manifest link from your library. Bluefin can display compatible public domain scans from that site.'},
  libby: {sites:['libbyapp.com','libbyapp.link','overdrive.com'],kinds:'Books, audiobooks, magazines and Extras',action:'Read or listen in Libby',help:'Use Share on the title page to copy its public link. Open Shelf to borrow, renew or return.'},
  hoopla: {sites:['hoopladigital.com'],kinds:'Films, series, music, books, audio, comics and passes',action:'Open on Hoopla',help:'Save a title page. Check Instant borrows and Flex availability on Hoopla before you borrow.'},
  kanopy: {sites:['kanopy.com'],kinds:'Films, series and courses',action:'Open on Kanopy',help:'Use Share → Embed This Video on Kanopy. Paste that code or its embed link to watch here. Regular links open on Kanopy.'},
  palace: {sites:['catalog.thepalaceproject.org'],kinds:'Ebooks and audiobooks',action:'Open in Palace',help:'Browse public records here. Sign in with Palace to borrow, reserve or return a title.'},
  cloud: {sites:['yourcloudlibrary.com','cloudlibrary.com'],kinds:'Books, audio, magazines, newspapers, comics and video',action:'Open in CloudLibrary',help:'Use My Books for loans and holds. Your library’s additional collections can require their own reader.'},
  borrowbox: {sites:['borrowbox.com'],kinds:'Ebooks, audiobooks, magazines and newspapers',action:'Open in BorrowBox',help:'Use your library’s BorrowBox site. If your loan permits an MP3 transfer, choose the files here before the loan ends.',local:'audio'},
  comics: {sites:['comicsplusapp.com','librarypass.com'],kinds:'Comics, manga and graphic novels',action:'Read in Comics Plus',help:'Use your library collection link. Choose Library access for continuing access without a return date.'},
  freegal: {sites:['freegalmusic.com'],kinds:'Music, playlists and music videos',action:'Open in Freegal',help:'Choose MP3 files you are allowed to keep. Streaming-only items stay on Freegal.',local:'audio'},
  naxos: {sites:['naxosmusiclibrary.com','naxosmusiclibrary.com.au'],kinds:'Classical music, jazz and other recordings',action:'Listen on Naxos',help:'Sign in through your library’s Naxos link. End your listening session there to release the library seat.'},
  pressreader: {sites:['pressreader.com'],kinds:'Newspapers and magazines',action:'Read in PressReader',help:'Use the library login. Track the remote access window as a pass and reconnect through the library when it ends.'},
  flipster: {sites:['ebscohost.com','ebsco.com','ebsco.io'],kinds:'Magazine issues',action:'Read in Flipster',help:'Use your institution’s Flipster link. Check the issue’s offline expiry separately.'},
  biblioboard: {sites:['biblioboard.com'],kinds:'Local books, documents, images, audio and video',action:'Open in BiblioBoard',help:'Choose a public collection or use your library’s location or account verification.'},
  beamafilm: {sites:['beamafilm.com'],kinds:'Films, documentaries and series',action:'Watch on Beamafilm',help:'Check your library’s terms and the viewing window before starting a film.'},
  onleihe: {sites:['onleihe.de','onleihe.com','onleihe.at','onleihe.ch'],kinds:'Books, audio and periodicals',action:'Open in Onleihe',help:'Use the reader or app offered by your regional Onleihe service for protected titles.'},
  ebiblio: {sites:['ebiblio.es','ebiblio.cat'],kinds:'Books, audio and periodicals',action:'Open in eBiblio',help:'Select the regional service linked to your card and use its reader and return options.'},
  cantook: {sites:['pretnumerique.ca','cantookstation.com'],kinds:'Books and audiobooks',action:'Open in Prêtnumérique',help:'Open the title at your institution and choose the reader or app offered for its license.'},
  nlb: {sites:['nlb.gov.sg'],kinds:'Digital books, periodicals, articles and databases',action:'Open at NLB',help:'Sign in with myLibrary ID. Individual resources can have a separate partner login or location requirement.'},
  catalog: {kinds:'Library catalog and patron account',action:'Open at library',help:'Use a stable catalog permalink. For physical items confirm return or renewal with the library.'},
  opds: {kinds:'Catalog and personal bookshelf',action:'Open at library',help:'Read or play supported unprotected acquisitions. Licensed formats require the library’s reader.'},
  other: {kinds:'Library resource',action:'Open at provider',help:'Use an official, public title link on the saved site.'}
}

export function kanopyEmbed(raw) {
  const s=raw.trim()
  // Read the source attribute as data. Never parse pasted markup into a document.
  const code=/^<iframe\s[^<>]*?\bsrc\s*=\s*(["'])(https:\/\/[^"'<> ]+)\1[^<>]*>\s*<\/iframe>$/i.exec(s)
  let u
  try {u=new URL((code?.[2]??s).replaceAll('&amp;','&'))} catch {return null}
  if (u.protocol!=='https:' || u.port || u.username || u.password || u.hash ||
      !/^([a-z0-9-]+\.)?kanopy\.com$/.test(u.hostname) ||
      !/^\/(?:[\w-]+\/){0,2}embed\/(?:video\/)?\d{1,15}\/?$/.test(u.pathname)) return null
  for(const [k,v] of u.searchParams) {
    if(!(k==='v'&&/^\d{1,12}$/.test(v)) && !(k==='frontend'&&v==='kui')) return null
  }
  return u.href
}

export function titleLink(card,raw) {
  if(!raw) return ''
  const bad=()=>{throw Error('Use a public title link from this service. Leave out access codes, account links and tracking parameters.')}
  if(typeof raw!=='string'||raw.length>2500) bad()
  if(card.service==='kanopy') {
    const src=kanopyEmbed(raw)
    if(src) return src
  }
  if(!/^https:\/\/[^?#\s\\]+$/i.test(raw)||raw.length>600) bad()
  let u,path
  try {u=new URL(raw);path=decodeURIComponent(u.pathname)} catch {bad()}
  const policy=providers[card.service]
  const approved=policy?.sites?.some(d=>u.hostname===d||u.hostname.endsWith('.'+d))
  if(!policy||u.username||u.password||u.port||(!approved && u.origin!==new URL(card.portal).origin)||
     /(^|\/)(login|signin|sign-in|auth|oauth|redirect|session|token|password|sso|account)(\/|$)|[?#\\\u0000-\u001f]/i.test(path)) bad()
  return u.href
}

export function palaceRoutes(portal) {
  const code=/^https:\/\/catalog\.thepalaceproject\.org\/([A-Z]{2}\d{4})\/?$/.exec(portal)?.[1]
  if(!code) return null
  const web='https://catalog.thepalaceproject.org/'+code
  const base='https://'+code.slice(0,2).toLowerCase()+'.thepalaceproject.org/'+code+'/'
  return {web,base,loans:web+'/loans',login:web+'/login'}
}

export const collections = {
  'early-films-of-new-york-1898-to-1906':['Early films of New York','Movies',1906],
  'national-jukebox':['National Jukebox','Music',1922],
  'childrens-book-selections':['Classic children’s books','Books',1929],
  'chronicling-america':['Historic newspapers','Newspapers',1929]
}
const text=(value,max=160)=>typeof value==='string'?value.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g,' ').trim().slice(0,max):''
const problem=()=>{throw Error('This catalog did not return a supported record. Open the original library page instead.')}
const acquire='http://opds-spec.org/acquisition'
const mediaTypes=/^(?:audio\/(?:mpeg|mp4|ogg|wav|flac|aac)|video\/(?:mp4|webm|ogg)|text\/plain|application\/epub\+zip)$/
export function directLink(link,base,mode='open') {
  if(!link || !base || link.templated || link.properties?.indirectAcquisition?.length ||
    link.properties?.encrypted || link.properties?.drm || !link.href) return null
  const type=text(link.type).toLowerCase().split(';')[0].trim()
  const rel=[link.rel].flat()
  if(!mediaTypes.test(type)) return null
  const sample=rel.includes(acquire+'/sample')||rel.includes('preview')
  if(mode==='loan') {
    const a=link.properties?.availability
    if(!rel.includes(acquire)||a?.state!=='available'||!(Date.parse(a.until)>Date.now())) return null
  } else if(!sample&&!rel.includes(acquire+'/open-access')) return null
  let url
  try {url=new URL(link.href,base)} catch {return null}
  if(url.protocol!=='https:'||url.username||url.password||url.hash||url.href.length>2048||url.port) return null
  if(url.origin!==new URL(base).origin) {
    if(mode==='loan'||!sample||!/^https:\/\/[a-z]{2}\.thepalaceproject\.org\//.test(base)||
       url.hostname!=='market.thepalaceproject.org'||!/^\/item\/\d+\/preview(?:\.mp3)?$/.test(url.pathname)) return null
  }
  return {type,href:url.href,sample}
}

// Reads have a budget for both compressed and expanded HTTP responses.
export async function bounded(body,max) {
  if(!body) problem()
  const reader=body.getReader(),parts=[]
  let size=0
  for(;;) {
    const {done,value}=await reader.read()
    if(done) break
    if((size+=value.byteLength)>max) {await reader.cancel();throw Error('This file is too large for the in-app reader. Use the library’s app.')}
    parts.push(value)
  }
  return new Blob(parts)
}

const lastRequest=new Map()
export async function request(url,signal,{credentials='omit',type,max=6*1024*1024,send=fetch}={}) {
  const host=new URL(url).hostname
  if(['www.loc.gov','openlibrary.org'].includes(host)) {
    const wait=(lastRequest.get(host)??0)-Date.now()
    if(wait>6000) throw Error('Please wait '+Math.ceil(wait/1000)+' seconds before requesting another page.')
    lastRequest.set(host,Date.now()+Math.max(0,wait)+(host==='www.loc.gov'?3200:1100))
    if(wait>0) await new Promise(resolve=>setTimeout(resolve,wait))
    signal?.throwIfAborted()
  }
  const r=await send(url,{credentials,cache:'no-store',redirect:'error',referrerPolicy:'no-referrer',mode:'cors',signal})
  if(!r.ok) {
    if(r.status===429) {
      lastRequest.set(host,Date.now()+Math.max(60,Number(r.headers.get('retry-after'))||60)*1000)
      throw Error('The library has reached its request limit. Please try later.')
    }
    if([401,403].includes(r.status)) throw Error('Access was declined. Check your library sign-in or open the original page.')
    throw Error('The library could not supply this item. Please try later.')
  }
  const mime=r.headers.get('content-type')?.split(';')[0].trim().toLowerCase()
  if(type && mime!==type) problem()
  const blob=await bounded(r.body,max)
  signal?.throwIfAborted()
  if(type) return blob.slice(0,blob.size,type)
  const data=await blob.text()
  if(['application/json','application/ld+json','application/opds+json','application/opds-authentication+json','application/vnd.opds.authentication.v1.0+json'].includes(mime)) return JSON.parse(data)
  if(!['application/atom+xml','application/xml','text/xml'].includes(mime)||/<!DOCTYPE|<!ENTITY/i.test(data)) problem()
  const xml=new DOMParser().parseFromString(data,'application/xml')
  if(xml.documentElement.localName!=='feed'||xml.getElementsByTagName('parsererror').length) problem()
  return xml.documentElement
}

const inside=(url,base)=>{
  try{
    const u=new URL(url,base)
    return u.origin===new URL(base).origin&&!u.username&&!u.password&&!u.hash?u.href:null
  }catch{return null}
}
const nodes=(el,name)=>[...el.children].filter(node=>node.localName===name)
const value=(e,name)=>text(nodes(e,name)[0]?.textContent)
function atom(feed,base,palace) {
  const records=[]
  for(const e of nodes(feed,'entry').slice(0,650)) {
    const links=nodes(e,'link')
    const get=rel=>links.find(l=>l.getAttribute('rel')===rel)
    const borrow=get(acquire+'/borrow')
    const kind=e.getAttributeNS('http://schema.org/','additionalType')??''
    const formats=links.flatMap(l=>[l.getAttribute('type'),...[...l.getElementsByTagNameNS('*','indirectAcquisition')].map(a=>a.getAttribute('type'))]).join(' ')
    const category=/audiobook/i.test(kind+' '+formats)?'Audiobooks':/audio\//.test(formats)?'Music':/video\//.test(formats)?'Movies':'Books'
    const title=value(e,'title')
    if(!title) continue
    const alt=inside(get('alternate')?.getAttribute('href')||'',base)
    const page=palace&&alt?.startsWith(palace.base+'works/')&&!new URL(alt).search&&!alt.endsWith('/borrow')
      ?palace.web+'/book/'+encodeURIComponent(alt):null
    const status=borrow&&nodes(borrow,'availability')[0]?.getAttribute('status')
    const copies=borrow&&nodes(borrow,'copies')[0]?.getAttribute('available')
    const queue=borrow&&nodes(borrow,'holds')[0]?.getAttribute('total')
    const available=status==='available'?'Available':status==='unavailable'?'All copies in use':null
    const count=/^\d+$/.test(copies)&&Number(copies)>0?copies+(copies==='1'?' available copy':' available copies'):available
    const info=[count,/^\d+$/.test(queue)&&Number(queue)>0?queue+(queue==='1'?' hold':' holds'):''].filter(Boolean).join(' · ')
    const previews=[]
    const files=[]
    for(const l of links) {
      if(nodes(l,'indirectAcquisition').length) continue
      const link=directLink({href:l.getAttribute('href'),type:l.getAttribute('type'),rel:l.getAttribute('rel')},base)
      if(link) (link.sample?previews:files).push(link)
    }
    // An ordinary publisher sample URL is a handoff, never an embed.
    const previewPage=links.map(l=>l.getAttribute('rel')==='preview'&&l.getAttribute('href')).find(href=>
      /^https:\/\/samples\.overdrive\.com\/\?crid=[a-f\d-]{36}&\.[a-z0-9-]+\.overdrive\.com$/i.test(href))
    records.push({title,identifier:nodes(e,'id')[0]?.textContent,kind:category,previewPage,author:nodes(e,'author').map(a=>value(a,'name')).slice(0,3).join(', '),
      group:text(get('collection')?.getAttribute('title')),info,page,files,previews})
  }
  const next=nodes(feed,'link').find(l=>l.getAttribute('rel')==='next')?.getAttribute('href')
  return {records,next:next&&inside(next,base)}
}

function opds2(data,base,classify) {
  if(!Array.isArray(data?.publications)&&!Array.isArray(data?.groups)&&!Array.isArray(data?.navigation)) problem()
  const records=[]
  for(const chunk of [data,...(data.groups??[])]) {
    for(const pub of (chunk.publications??[]).slice(0,500)) {
      if(records.length>=500) break
      const m=pub.metadata
      const title=text(typeof m?.title==='string'?m.title:Object.values(m?.title??{})[0])
      if(!title||!Array.isArray(pub.links))continue
      const links=pub.links.map(l=>directLink(l,base)).filter(Boolean)
      const author=[m.author].flat().map(a=>text(a?.name??a)).filter(Boolean).slice(0,3).join(', ')
      records.push({title,identifier:m.identifier,kind:classify(pub),author,group:text(chunk.metadata?.title),
        files:links.filter(l=>!l.sample),previews:links.filter(l=>l.sample)})
    }
  }
  const next=data.links?.find(l=>[l.rel].flat().includes('next'))?.href
  const sections=(data.navigation??[]).slice(0,80).map(l=>({name:text(l.title),url:inside(l.href,base)})).filter(r=>r.name&&r.url)
  return {records,sections,next:next&&inside(next,base)}
}

export function openLibrary(data) {
  if(!Array.isArray(data?.docs)) problem()
  const records=[]
  for(const work of data.docs) {
    const ed=work.editions?.docs?.find(e=>e.ebook_access==='public'&&e.ia?.some(id=>/^[\w-][\w.-]{1,159}$/.test(id)))
    const id=ed?.ia.find(id=>/^[\w-][\w.-]{1,159}$/.test(id))
    if(!id||!/^\/books\/OL\d+M$/.test(ed.key)||!text(work.title))continue
    records.push({title:text(ed.title)||text(work.title),kind:'Books',author:text(work.author_name?.slice(0,3).join(', ')),
      page:'https://openlibrary.org'+ed.key,archive:id})
  }
  return {records}
}

function locURL(link) {
  try {
    const u=new URL(link)
    if(u.origin==='https://tile.loc.gov'&&!u.username&&!u.password&&!u.search&&!u.hash&&
      /^\/(?:storage-services|image-services|streaming-services)\//.test(u.pathname))return u.href
  } catch {}
  return null
}
export function congress(data,collection) {
  if(!Array.isArray(data?.results)||!Object.hasOwn(collections,collection)) problem()
  const [,kind,latest]=collections[collection],records=[]
  for(const entry of data.results) {
    const page=entry.id?.replace(/^http:/,'https:')
    if(!/^https:\/\/www\.loc\.gov\/item\/[\w./-]+\/$/.test(page)||!text(entry.title)) continue
    const r=entry.resources?.[0],year=Number(entry.date?.slice(0,4))
    const playable=entry.access_restricted===false&&year>0&&year<=latest
    const file=playable&&locURL(kind==='Music'?r?.media:kind==='Movies'?r?.video:'')
    const media=file&&/\.(mp3|mp4)$/i.test(file)?file:null
    const scan=playable&&['Books','Newspapers'].includes(kind)&&(r?.files>0||Array.isArray(r?.files))
    records.push({title:text(entry.title),kind,author:text(entry.date),page,collection,media,scan,info:media||scan?'':'Open at the Library of Congress'})
  }
  return {records}
}

export async function scannedPages(page,signal,existing) {
  if(!/^https:\/\/www\.loc\.gov\/item\/[\w./-]+\/$/.test(page)) problem()
  const data=existing??await request(page+'?fo=json&at=resources',signal,{max:12*1024*1024})
  const files=data.resources?.[0]?.files
  if(!Array.isArray(files)||!files.length) problem()
  const pages=files.map(group=>{
    const candidates=group.filter(f=>locURL(f.url)&&['image/jpeg','image/jpg','image/png'].includes(f.mimetype))
    const best=candidates.sort((a,b)=>Math.abs(1600-a.width)-Math.abs(1600-b.width))[0]
    const info=group.find(f=>locURL(f.info)&&f.info.endsWith('/info.json')&&f.width>=1600)
    if(info&&(!best||best.width<900))return info.info.replace(/info[.]json$/,'full/1600,/0/default.jpg')
    return best?.url
  })
  if(!pages.some(Boolean)) problem()
  return pages
}

const wellcomeManifest=/^https:\/\/iiif\.wellcomecollection\.org\/presentation\/(?:v2\/)?[a-z0-9_-]+$/
const wellcomeWork=/^https:\/\/wellcomecollection\.org\/works\/[a-z0-9]{8}$/
export function wellcome(data) {
  if(!Array.isArray(data?.results))problem()
  const records=[]
  for(const work of data.results) {
    const page='https://wellcomecollection.org/works/'+work.id
    if(!wellcomeWork.test(page)||!text(work.title)||work.workType?.id!=='a')continue
    const loc=work.items?.flatMap(item=>item.locations??[]).find(l=>
      l.locationType?.id==='iiif-presentation'&&wellcomeManifest.test(l.url)&&l.license?.id==='pdm'&&
      l.accessConditions?.length&&l.accessConditions.every(a=>a.status?.id==='open'&&a.method?.id==='view-online'))
    if(loc)records.push({page,title:text(work.title),kind:'Books',manifest:loc.url,info:'Wellcome Collection · Public Domain Mark'})
  }
  return {records,next:!!data.nextPage}
}

// A manifest describes a presentation. It alone is not a grant of access.
// Require a public domain declaration, unprotected, same-site image bodies
// and a single scan per page. Never run attribution markup as HTML.
export function iiifPages(data,manifest) {
  const allowed=value=>typeof value==='string'&&/^https?:\/\/creativecommons\.org\/publicdomain\/(?:zero|mark)\/1\.0\/?$/.test(value)
  const refused=()=>{throw Error('This edition needs the library’s viewer. Check the original record for rights and access.')}
  const v3=data?.type==='Manifest'
  const rights=v3?data.rights:data?.license
  if(!allowed(rights)||(!v3&&data?.['@type']!=='sc:Manifest'))refused()
  const check=part=>{
    if(!part||part.requiredStatement||part.attribution||part.auth||
      part.license&&!allowed(part.license)||part.rights&&!allowed(part.rights))refused()
    for(const service of [part.service,part.services].flat().filter(Boolean)){
      if(service.profile==='http://wellcomelibrary.org/ld/iiif-ext/access-control-hints'&&
         wellcomeManifest.test(manifest)&&(!v3?service.accessHint==='open':
         service.label?.en?.length===1&&service.label.en[0]==='open'&&
         service.metadata?.length===1&&service.metadata[0].label?.en?.[0]==='Open'))continue
      if(/auth|login|token|access.?control|logout|cookie|restricted/i.test(JSON.stringify(service)))refused()
    }
  }
  check(data)
  const sequence=v3?data:data.sequences?.[0]
  if(!v3){if(data.sequences?.length!==1)refused();check(sequence)}
  const canvases=v3?data.items:sequence.canvases
  if(!Array.isArray(canvases)||!canvases.length||canvases.length>4000)refused()
  const pages=canvases.map(canvas=>{
    check(canvas)
    if(v3){if(canvas.items?.length!==1)refused();check(canvas.items[0])}
    const images=v3?canvas.items[0].items:canvas.images
    if(images?.length!==1)refused()
    const annotation=images[0]
    if(annotation.motivation!==(v3?'painting':'sc:painting'))refused()
    check(annotation)
    const body=v3?annotation.body:annotation.resource
    check(body)
    const url=v3?body.id:body['@id']
    if((v3?body.type!=='Image':body['@type']!=='dctypes:Image')||
      !['image/jpeg','image/png','image/webp'].includes(body.format)||typeof url!=='string'||
      /[?#\\\s]/.test(url)||inside(url,manifest)!==url||!url.startsWith('https:'))refused()
    return url
  })
  const label=v3?Object.values(data.label??{}).flat()[0]:data.label
  return {title:text(label)||'Library scan',pages,rights:rights.replace(/^http:/,'https:')}
}

export function validManifest(service,portal,ref) {
  return service==='wellcome'?wellcomeWork.test(ref.page)&&wellcomeManifest.test(ref.manifest):
    service==='iiif'&&ref.page===portal&&ref.manifest===portal
}

export async function browseCatalog({service,portal,term='',collection,index=1,url},signal,classify) {
  const palace=service==='palace'&&palaceRoutes(portal)
  if(palace) {
    url??=palace.base+(term?'search/?entrypoint=All&order=relevance&available=all&search_type=default&q='+encodeURIComponent(term):'groups/')
    if(!url.startsWith(palace.base)||!['groups/','search/'].includes(url.slice(palace.base.length).split('?')[0])) problem()
  } else if(service==='wellcome') {
    if(term.trim().length<2)throw Error('Use at least two letters or digits.')
    const params=new URLSearchParams({query:term,'items.locations.license':'pdm','items.locations.accessConditions.status':'open',
      include:'items',pageSize:12,workType:'a',page:index})
    return wellcome(await request('https://api.wellcomecollection.org/catalogue/v2/works?'+params,signal))
  } else if(service==='openlibrary') {
    if(!term) throw Error('Enter an author or title.')
    const q=term.replace(/[^\p{L}\p{N}\s'-]/gu,' ').trim()
    if(q.length<2) throw Error('Use at least two letters or digits.')
    const params=new URLSearchParams({q:'('+q+') AND ebook_access:public AND ia:*',fields:'key,title,author_name,editions,editions.key,editions.ebook_access,editions.ia,editions.title',limit:16,page:index})
    const data=await request('https://openlibrary.org/search.json?'+params,signal)
    return {...openLibrary(data),next:data.numFound>16*index}
  } else if(service==='congress') {
    if(!Object.hasOwn(collections,collection)) problem()
    const params=new URLSearchParams({fo:'json',at:'results,pagination',c:10,sp:index})
    if(term) params.set('q',term)
    const data=await request('https://www.loc.gov/collections/'+collection+'/?'+params,signal)
    return {...congress(data,collection),next:!!data.pagination?.next}
  } else if(service==='opds') {
    url??=portal
    if(inside(url,portal)!==url||!url.startsWith('https:')) problem()
  } else problem()
  const data=await request(url,signal)
  const result=data.localName==='feed'?atom(data,url,palace):opds2(data,url,classify)
  // Only the already saved public entry point can be used for reopening.
  // Neither an acquisition URL nor a page cursor belongs in preferences.
  if(service==='opds'&&url===portal) {
    const unique=new Map()
    for(const r of result.records)unique.set(r.identifier,1+(unique.get(r.identifier)??0))
    await Promise.all(result.records.map(async r=>{
      if(!r.files?.length||typeof r.identifier!=='string'||!r.identifier.trim()||r.identifier.length>2048||unique.get(r.identifier)!==1)return
      const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(r.identifier))
      r.publication=Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,'0')).join('')
    }))
  }
  if(term&&!palace) result.records=result.records.filter(r=>(r.title+' '+r.author).toLowerCase().includes(term.toLowerCase()))
  return result
}

// Libby exports are reading lists or history, never proof of current loans.
// Ignore unrelated spreadsheet columns and discard private and tracking URLs.
export function libbyList(raw) {
  if(typeof raw!=='string'||raw.length>2097152)problem()
  const sep=raw.split(/\r?\n/,1)[0].includes('\t')?'\t':','
  const lines=[]
  let quoted=false,cell='',line=[]
  for(let i=0;i<=raw.length;i++) {
    const ch=raw[i]??'\n'
    if(ch==='"'&&quoted&&raw[i+1]==='"'){cell+='"';i++}
    else if(ch==='"'&&(quoted||!cell))quoted=!quoted
    else if(!quoted&&(ch===sep||ch==='\n')) {
      line.push(cell.trim())
      cell=''
      if(line.length>128||lines.length>8000)problem()
      if(ch==='\n'){lines.push(line);line=[]}
    } else cell+=ch
  }
  const header=lines.shift()?.map(h=>h.toLowerCase().replace(/[^a-z]/g,''))??[]
  const column=(...names)=>header.findIndex(h=>names.includes(h))
  const title=column('title','titlename','booktitle')
  const format=column('format','mediatype','type','mediatypename')
  const link=column('url','link','titleurl','libbyurl','titlelink','libbylink')
  if(quoted||title<0)throw Error('Export a Libby tag as Spreadsheet → Titles. A Title column is required.')
  const out=new Map()
  for(const row of lines) {
    const name=text(row[title])
    if(!name)continue
    const kind=/audio|mp3/i.test(row[format])?'Audiobooks':/magazine|periodical/i.test(row[format])?'Magazines':'Books'
    let titleURL=''
    if(row[link]) {
      try {titleURL=titleLink({service:'libby',portal:'https://libbyapp.com/'},row[link])} catch {}
    }
    const key=JSON.stringify([name,kind,titleURL])
    out.set(key,{title:name,kind,titleLink:titleURL})
    if(out.size>500)throw Error('Filter the tag to 500 titles or fewer before exporting.')
  }
  if(!out.size)throw Error('No titles were found.')
  return [...out.values()]
}

export async function congressItem(record,signal) {
  const page=record.page
  if(!/^https:\/\/www\.loc\.gov\/item\/[\w./-]+\/$/.test(page))problem()
  const data=await request(page+'?fo=json&at=item,resources',signal,{max:12*1024*1024})
  const entry=congress({results:[{...data.item,resources:data.resources}]},record.collection).records[0]
  if(!entry||entry.page!==page)problem()
  if(entry.scan)entry.pages=await scannedPages(page,signal,data)
  return entry
}
