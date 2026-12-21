// Run with the same browsers as library-cards-browser.mjs. Exercise the web
// client's actual CSP with local fixtures at distinct HTTPS origins.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {execFileSync} from 'node:child_process'
import {readFileSync,existsSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import {join} from 'node:path'

const engine=process.argv[2]??'chromium'
const dir=process.argv[3]??fileURLToPath(new URL('../site/',import.meta.url))
const policy=readFileSync(join(dir,existsSync(join(dir,'_headers'))?'_headers':'../../_headers'),'utf8').split('\n')[1].split(': ').slice(1).join(': ')
const origin='https://client.example.org'
const catalog='https://library.example.org'
const acquisition='http://opds-spec.org/acquisition'
const palace='https://ma.thepalaceproject.org/MA0035/'
const embed='https://www.kanopy.com/en/test/embed/video/123'
const epub=execFileSync('python3',['-c',[
  'import sys,zipfile,io',
  'data=io.BytesIO()',
  'with zipfile.ZipFile(data,"w",compression=zipfile.ZIP_DEFLATED) as book:',
  ' book.writestr("mimetype","application/epub+zip")',
  ' book.writestr("META-INF/container.xml",\'<container><rootfile full-path="OEBPS/content.opf"/></container>\')',
  ' book.writestr("OEBPS/content.opf",\'<package><manifest><item id="a" href="one.xhtml" media-type="application/xhtml+xml"/><item id="b" href="two.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>\')',
  ' book.writestr("OEBPS/one.xhtml",\'<html><body><h1>Chapter one</h1><p>First page</p><script>window.unsafe=true</script><img src="https://never.example.org/test"/></body></html>\')',
  ' book.writestr("OEBPS/two.xhtml","<html><body><p>Next page</p></body></html>")',
  'sys.stdout.buffer.write(data.getvalue())'
].join('\n')])
const browser=await createRequire(import.meta.url)('playwright')[engine].launch()
try {
  const ctx=await browser.newContext({viewport:{width:375,height:740},isMobile:true,hasTouch:true,reducedMotion:'reduce'})
  const page=await ctx.newPage(),errors=[],seen=[]
  const pixel=Buffer.from(await page.evaluate(()=>{
    const canvas=document.createElement('canvas')
    canvas.width=canvas.height=1
    return canvas.toDataURL().split(',')[1]
  }),'base64')
  let revoked=false
  const until=new Date(Date.now()+86400000).toISOString()
  const shelf={publications:[{metadata:{identifier:'urn:test:1',title:'Loaned book'},links:[{
    href:'/loan?secret=private',type:'text/plain',rel:acquisition,properties:{availability:{state:'available',until}}}]}]}
  const headers={'access-control-allow-origin':origin,'access-control-allow-credentials':'true'}
  page.setDefaultTimeout(7000)
  page.on('pageerror',e=>errors.push(e.message))
  page.on('console',e=>{if(/Content Security Policy|Refused to frame/i.test(e.text()))errors.push(e.text())})
  await ctx.route('**/*',async route=>{
    const req=route.request(),u=new URL(req.url())
    if(u.origin===origin) {
      if(u.pathname==='/') return route.fulfill({contentType:'text/html',headers:{'content-security-policy':policy},
        body:'<meta name="viewport" content="width=device-width"><link rel="stylesheet" href="/style.css">'})
      if(/^\/(library-(?:reader|access|cards|player)\.js|style\.css|libraries-us\.json)$/.test(u.pathname)) return route.fulfill({
        body:readFileSync(join(dir,u.pathname)),contentType:u.pathname.endsWith('.js')?'text/javascript':u.pathname.endsWith('.css')?'text/css':'application/json'})
      return route.abort()
    }
    seen.push(u.pathname)
    if(req.method()!=='GET')errors.push('unexpected write')
    if(u.origin===catalog) {
      if(req.headers().referer)errors.push('unexpected referrer')
      if(u.pathname==='/')return route.fulfill({headers,json:{links:[{rel:'http://opds-spec.org/shelf',href:'/shelf'}],publications:[
        {metadata:{identifier:'urn:stays-local-only',title:'Open book'},links:[{rel:acquisition+'/open-access',href:'/book.epub',type:'application/epub+zip'}]},
        {metadata:{title:'Restricted'},links:[{rel:acquisition+'/borrow',href:'/never',type:'application/epub+zip'}]}
      ]}})
      if(u.pathname==='/shelf')return route.fulfill({headers,json:revoked?{publications:[]}:shelf})
      if(u.pathname==='/book.epub')return route.fulfill({headers,contentType:'application/epub+zip',body:epub})
      if(u.pathname==='/loan')return route.fulfill({headers,contentType:'text/plain',body:'Only with a fresh loan.'})
    }
    if(req.url()===palace+'authentication_document')return route.fulfill({headers,contentType:'application/vnd.opds.authentication.v1.0+json',
      body:JSON.stringify({links:[{rel:'register',href:'https://library.example.org/card'},{rel:'help',href:'javascript:alert(1)'},
        {rel:'alternate',href:'https://library.example.org/?token=secret'},{rel:'http://opds-spec.org/shelf',href:palace+'never'}]})})
    if(u.hostname==='www.loc.gov') {
      const item={title:'Scanned pages',date:'1860',id:'https://www.loc.gov/item/123/',access_restricted:false,resources:[{files:2}]}
      const files=[1,2].map(i=>[{mimetype:'image/jpeg',width:1600,url:'https://tile.loc.gov/storage-services/'+i+'.jpg'}])
      return route.fulfill({headers,json:u.pathname.includes('/item/')?{item,resources:[{files}]}:{results:[item]}})
    }
    if(u.hostname==='tile.loc.gov')return route.fulfill({headers,contentType:'image/png',body:pixel})
    if(req.url()===palace+'groups/')return route.fulfill({headers,contentType:'application/atom+xml',
      body:'<feed xmlns="http://www.w3.org/2005/Atom" xmlns:opds="http://opds-spec.org/2010/catalog"><entry><title>Island</title><author><name>Writer</name></author><link rel="alternate" href="'+palace+'works/ISBN/9780000000000"/><link rel="'+acquisition+'/borrow" href="/never"><opds:availability status="available"/><opds:copies available="3"/></link></entry></feed>'})
    if(u.hostname==='openlibrary.org')return route.fulfill({headers,json:{numFound:1,docs:[{title:'Tiny book',editions:{docs:[{key:'/books/OL1M',ebook_access:'public',ia:['tinybook']}]}}]}})
    if(req.url()===embed||req.url()==='https://archive.org/embed/tinybook')return route.fulfill({contentType:'text/html',body:'<p>Provider controls</p>'})
    errors.push('unexpected '+u.hostname+u.pathname)
    return route.abort()
  })
  await page.goto(origin)
  await page.evaluate(async()=>{
    const {libraryCards,services}=await import('/library-cards.js')
    const seed=['opds','kanopy','libby','palace'].map(service=>({service,id:crypto.randomUUID(),library:'Example',
      portal:({opds:'https://library.example.org/',palace:'https://catalog.thepalaceproject.org/MA0035'})[service]||services[service][1],items:[]}))
    window.stored=JSON.stringify(seed)
    window.bluefinPreferences={getItem:()=>window.stored,setItem:(_,v)=>{window.stored=v}}
    window.cards=libraryCards()
    cards.open()
  })
  const d=page.locator('#library-cards')
  const button=name=>d.getByRole('button',{name})
  const click=name=>button(name).tap()
  const expectText=text=>d.getByText(text).first().waitFor()
  const back=()=>click('Back')
  const home=async()=>{
    await click('Done')
    await d.waitFor({state:'detached'})
    await page.evaluate(()=>{cards.open()})
  }
  assert.deepEqual(seen,[])
  await click(/OPDS catalog/)
  await click('Browse catalog')
  await click(/Restricted/)
  assert.equal(await button(/Read in Bluefin/).count(),0)
  await back()
  await click(/Open book/)
  await click('Save to My Library')
  await click(/Read in Bluefin/)
  await expectText(/Chapter one/)
  assert.doesNotMatch(await d.locator('article').textContent(),/unsafe/)
  await click('Next')
  await expectText(/Next page/)
  await home()
  await click(/Open book/)
  await click(/Read in Bluefin/)
  await expectText(/Next page/)
  assert.doesNotMatch(await page.evaluate(()=>window.stored),/stays-local-only|book.epub/)
  await home()
  await click(/OPDS catalog/)
  await click('Sync or import')
  await d.getByLabel('Library catalog address').fill(catalog+'/')
  await click('Check bookshelf')
  await click('Update tracked items')
  await click('Update dates when I open this service')
  await expectText(/Loan dates and holds updated/)
  await home()
  revoked=true
  await click(/OPDS catalog/)
  await expectText(/bookshelf changed/)
  assert(await page.evaluate(()=>window.stored.includes('Loaned book')))
  await click('Stop automatic updates')
  revoked=false
  await click(/Loaned book/)
  assert(!seen.includes('/loan'))
  await click('Check library for reading')
  await expectText(/Only with a fresh loan/)
  await page.evaluate(t=>{
    window.realNow=Date.now
    Date.now=()=>Date.parse(t)+1
    document.dispatchEvent(new Event('visibilitychange'))
  },until)
  await expectText(/access window ended/)
  assert.equal(await d.locator('article').count(),0)
  await page.evaluate(()=>{Date.now=window.realNow})
  await back()
  revoked=true
  await click('Check library for reading')
  await expectText(/No supported direct loan/)
  assert.equal(seen.filter(v=>v==='/loan').length,1)
  assert.doesNotMatch(await page.evaluate(()=>window.stored),/secret|urn:test|private/)
  await home()
  await click(/Palace Project/)
  await click('Library card options')
  await expectText(/Get a library card/)
  assert.equal(await d.getByRole('link').count(),1)
  assert.equal(await d.getByRole('link').getAttribute('href'),catalog+'/card')
  await back()
  await click('Browse catalog')
  await click(/Island/)
  await expectText(/3 available copies/)
  assert.match(await d.getByRole('link',{name:/Borrow or place/}).getAttribute('href'),/^https:\/\/catalog\.thepalaceproject\.org\/MA0035\/book\//)
  await click('Save to My Library')
  await home()
  await click(/Kanopy/)
  await click('Add a Kanopy film')
  await d.getByLabel('Title',{exact:true}).fill('Library film')
  await d.getByLabel(/Kanopy embed/).fill('<iframe src="'+embed+'" allowfullscreen></iframe>')
  await click('Save item')
  assert(!seen.some(p=>p.endsWith('/123')))
  await click('Open Kanopy player')
  await d.frameLocator('iframe').getByText('Provider controls').waitFor()
  await back()
  assert.equal(await page.locator('iframe').count(),0)
  await home()
  await click(/Libby · OverDrive/)
  await click('Import a Libby list')
  await d.locator('input[type=file]').setInputFiles({name:'list.csv',mimeType:'text/csv',buffer:Buffer.from('Title,Format,URL\nSunlight,Audiobook,https://libbyapp.com/title/123')})
  assert(!await page.evaluate(()=>window.stored.includes('Sunlight')))
  await click('Save list')
  await click(/Sunlight/)
  assert.equal(await d.getByRole('link',{name:/Read or listen/}).getAttribute('href'),'https://libbyapp.com/title/123')
  await home()
  await click('Open Library')
  await d.getByRole('searchbox').fill('Tiny')
  await click('Search')
  await click(/Tiny book/)
  await click('Read in Bluefin')
  await d.frameLocator('iframe').getByText('Provider controls').waitFor()
  await back()
  await click('Save to My Library')
  await home()
  await click(/Tiny book/)
  await click('Read in Bluefin')
  await d.frameLocator('iframe').getByText('Provider controls').waitFor()
  assert.equal(await d.evaluate(el=>el.scrollWidth>el.clientWidth+1),false)
  await click('Done')
  await d.waitFor({state:'detached'})
  await page.evaluate(()=>{cards.open()})
  await click('Library of Congress')
  await d.getByRole('combobox').selectOption('childrens-book-selections')
  await click('Browse titles')
  await click(/Scanned pages/)
  await click('Save to My Library')
  await click('Read in Bluefin')
  await d.getByAltText('Page 1',{exact:true}).waitFor()
  await click('Next')
  await d.getByAltText('Page 2').waitFor()
  await click('Zoom in')
  await click('Fit page')
  await back()
  await expectText(/Resume at page or section 2/)
  await home()
  await click(/Scanned pages/)
  await click('Read in Bluefin')
  await d.getByAltText('Page 2').waitFor()
  assert.doesNotMatch(await page.evaluate(()=>window.stored),/tile.loc.gov|secret|private/)
  await page.evaluate(()=>window.dispatchEvent(new Event('bluefin-retire-media')))
  await d.waitFor({state:'detached'})
  // Exercise the production handoff as well as the standalone catalog.
  const selected=await page.evaluate(async()=>{
    const {libraryCards}=await import('/library-cards.js')
    const {libraryPlayer,libraryText}=await import('/library-player.js')
    window.cards=libraryCards({...libraryPlayer(),libraryText})
    const card=JSON.parse(window.stored).find(s=>s.service==='opds')
    const key=card.id+'.'+card.items.find(i=>i.title==='Open book').id
    const [handle,id,,format]=JSON.parse(await cards.open(key))
    const text=bluefinLibraryText(handle)
    bluefinLibraryRelease(handle)
    return {same:id===key,format,text}
  })
  assert(selected.same&&selected.format==='text')
  assert.match(selected.text,/Chapter one[\s\S]*Next page/)
  assert.doesNotMatch(selected.text,/unsafe/)
  revoked=false
  await page.evaluate(()=>{window.transfer=cards.open()})
  await click(/Loaned book/)
  await click('Check library for reading')
  await d.waitFor({state:'detached'})
  const result=await page.evaluate(async until=>{
    const message=await window.transfer
    const [key]=JSON.parse(message)
    const text=bluefinLibraryText(key)
    const expired=bluefinLibraryEnded(key)
    const clock=Date.now
    Date.now=()=>Date.parse(until)+1
    document.dispatchEvent(new Event('visibilitychange'))
    Date.now=clock
    return {text,expired:await expired,message}
  },until)
  assert.equal(result.text,'Only with a fresh loan.')
  assert(result.expired)
  assert.doesNotMatch(result.message,/secret|private|\/loan|urn:test/)
  await page.evaluate(()=>{window.transfer=cards.open()})
  await click(/Scanned pages/)
  await click('Read in Bluefin')
  await d.waitFor({state:'detached'})
  const scan=await page.evaluate(async()=>{
    const [key,,,format,,,count]=JSON.parse(await window.transfer)
    const bytes=await bluefinLibraryPage(key,0)
    bluefinLibraryRelease(key)
    return [format,count,bytes.length]
  })
  assert.deepEqual(scan,['scans',2,12])
  await page.evaluate(()=>{window.transfer=cards.open('return-from-reader')})
  await expectText(/Scanned pages/)
  await click('Done')
  await d.waitFor({state:'detached'})
  assert.deepEqual(errors,[])
  console.log(engine,'catalog, EPUB, fresh loan, expiry, revocation, Kanopy, Palace registration, Libby, hosted reader and page resume checks passed')
} finally {await browser.close()}
