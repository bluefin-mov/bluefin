// node tests/library-cards-browser.mjs [chromium|webkit] [packaged asset directory]
// Use isolated origins and synthetic records. No patron requests leave the test.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import {join} from 'node:path'

const engine=process.argv[2]??'chromium'
const assetDir=process.argv[3]??fileURLToPath(new URL('../site/',import.meta.url))
const origin='https://client.example.org'
const library='https://library.example.org'
const browser=await createRequire(import.meta.url)('playwright')[engine].launch()
try {
  const ctx=await browser.newContext({viewport:{width:375,height:740},isMobile:true,hasTouch:true,timezoneId:'America/New_York'})
  const page=await ctx.newPage()
  page.setDefaultTimeout(6000)
  const errors=[],requests=[]
  let denied=false
  page.on('pageerror',error=>errors.push(error.message))
  const loans={metadata:{numberOfItems:1},publications:[{
    metadata:{identifier:'urn:example:private-id',title:'River', '@type':'https://schema.org/Audiobook'},
    links:[{href:library+'/fulfill?token=private',rel:'http://opds-spec.org/acquisition',type:'audio/mpeg',
      properties:{availability:{state:'available',until:'2031-06-15T14:00Z'}}}]
  }]}
  await ctx.route('**/*',route=>{
    const req=route.request(),url=new URL(req.url())
    if(url.origin===origin && url.pathname==='/') return route.fulfill({contentType:'text/html',body:
      '<meta name="viewport" content="width=device-width"><link rel="stylesheet" href="/style.css">'})
    if(url.origin===origin && ['/library-cards.js','/library-access.js','/library-reader.js','/libraries-us.json','/style.css'].includes(url.pathname)) {
      assert(!url.search)
      requests.push(url.pathname)
      return route.fulfill({body:readFileSync(join(assetDir,url.pathname)),contentType:
        url.pathname.endsWith('.js')?'text/javascript':url.pathname.endsWith('.css')?'text/css':'application/json'})
    }
    if(url.origin===library && ['/catalog','/shelf'].includes(url.pathname)) {
      requests.push(url.pathname)
      assert(!req.headers().referer)
      assert.equal(req.method(),'GET')
      const status=denied && url.pathname==='/shelf'?401:200
      return route.fulfill({status,headers:{'Access-Control-Allow-Origin':origin,'Access-Control-Allow-Credentials':'true'},
        json:url.pathname==='/catalog'?{links:[{rel:'http://opds-spec.org/shelf',href:'/shelf'}]}:loans})
    }
    if(url.origin!==origin) errors.push(url.hostname)
    return route.abort()
  })
  await page.goto(origin)
  await page.evaluate(async()=>{
    const {libraryCards}=await import('/library-cards.js')
    window.values=new Map()
    window.bluefinPreferences={getItem:k=>values.get(k),setItem:(k,v)=>values.set(k,v)}
    window.bluefinConnectStorage={temporary:true}
    window.testCards=libraryCards()
    testCards.open()
  })
  const d=page.locator('dialog[open]')
  const click=name=>d.getByRole('button',{name}).tap()
  const data=()=>page.evaluate(()=>JSON.parse([...values.values()][0]))
  const layout=async()=>assert(await d.evaluate(el=>[el,el.querySelector('.card-body')].every(e=>e.scrollWidth<=e.clientWidth+1)&&el.offsetHeight<=innerHeight))
  await d.getByText(/temporary profile/).waitFor()
  await click('Add a library service')
  assert(!requests.includes('/libraries-us.json'))
  await d.getByRole('searchbox').fill('02116')
  await click(/Boston Public Library/)
  assert.match(await d.getByLabel('Official website').inputValue(),/^https:\/\/www.bpl.org\//)
  await d.getByRole('combobox',{name:'Service'}).selectOption('palace')
  assert.equal(await d.getByLabel('Official website').inputValue(),'https://catalog.thepalaceproject.org/MA0035')
  await d.getByRole('combobox',{name:'Service'}).selectOption('libby')
  await click('Save service')
  assert.equal(await d.locator('a').getAttribute('href'),'https://bpl.overdrive.com/')
  assert.match(await d.locator('a').getAttribute('rel'),/noreferrer/)
  assert.equal(await d.getByRole('button',{name:/Add The Palace Project/}).count(),1)
  await click('Track a loan')
  await d.getByLabel('Title',{exact:true}).fill('Manual entry')
  await d.getByRole('combobox',{name:'Access'}).selectOption('ready')
  await d.getByLabel('Claim by').fill('2031-05-14T15:00')
  await click('Save item')
  assert.equal((await data())[0].items[0].until,'2031-05-14T19:00:00.000Z')
  await click('Update dates')
  await d.getByRole('combobox',{name:'Access'}).selectOption('keep')
  await click('Save item')
  assert.equal((await data())[0].items[0].until,null)
  await click('Done')
  await page.locator('dialog').waitFor({state:'detached'})
  await page.evaluate(()=>{testCards.open()})
  await click('Add a library service')
  await d.getByRole('combobox',{name:'Location'}).selectOption('world')
  assert(!await d.getByRole('searchbox').isVisible())
  await d.getByLabel('Library or branch name').fill('Bibliothèque du quartier')
  await d.getByRole('combobox',{name:'Service'}).selectOption('opds')
  await d.getByLabel('Official website').fill(library+'/?private')
  await click('Save service')
  await d.getByRole('status').getByText(/public HTTPS/).waitFor()
  await d.getByLabel('Official website').fill(library)
  await click('Save service')
  await click('Sync or import')
  await d.getByLabel('Library catalog address').fill(library+'/catalog')
  await click('Check bookshelf')
  await d.getByText(/River · Due/).waitFor()
  assert.equal((await data())[1].items.length,0)
  await click('Update tracked items')
  const saved=await data()
  assert.equal(saved[1].items[0].kind,'Audiobooks')
  assert.doesNotMatch(JSON.stringify(saved),/private-id|token|fulfill/)
  denied=true
  await click('Refresh saved bookshelf')
  await d.getByRole('status').getByText(/Sign in again/).waitFor()
  assert.deepEqual(await data(),saved)
  const file=async object=>d.locator('input[type=file]').setInputFiles({name:'loans.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(object))})
  await file({...loans,links:[{rel:'next',href:library+'/page2'}]})
  await d.getByRole('status').getByText(/only part/).waitFor()
  assert.deepEqual(await data(),saved)
  await file(loans)
  await click('Update tracked items')
  await click(/River/)
  await layout()
  await click('Done')
  await page.locator('dialog').waitFor({state:'detached'})
  const rows=await page.evaluate(()=>JSON.parse(testCards.poll()))
  assert.equal(rows.length,2)
  await page.evaluate(id=>{testCards.open(id)},rows.find(r=>r[1]==='River')[0])
  await d.getByText('River',{exact:true}).waitFor()
  await click('Back')
  await click('Remove service')
  await click('Remove from Bluefin')
  assert.deepEqual(await data(),[saved[0]])
  await layout()
  await page.keyboard.press('Escape')
  await page.locator('dialog').waitFor({state:'detached'})
  assert.equal(requests.filter(p=>p==='/libraries-us.json').length,1)
  assert.deepEqual(requests.filter(p=>p==='/shelf'||p==='/catalog'),['/catalog','/shelf','/catalog','/shelf'])
  assert.deepEqual(errors,[])
  console.log(engine,'library cards, provider links, calendar times, consent, OPDS, sign-out, imports, cleanup passed')
} finally { await browser.close() }
