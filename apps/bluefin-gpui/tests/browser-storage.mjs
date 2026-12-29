// Exercises the actual storage module and service worker with disposable keys.
// node tests/browser-storage.mjs [chromium|webkit|firefox]
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {createServer} from 'node:http'
import {readFileSync} from 'node:fs'
const engine = process.argv[2] || 'chromium'
const assets = new Map([
  ['/mesh-platform.js', readFileSync(new URL('../../bluefin-universal/mesh-platform.js', import.meta.url))],
  ['/provider.js', readFileSync(new URL('../provider.js', import.meta.url))],
  ['/files.js', readFileSync(new URL('../site/files.js', import.meta.url))],
  ['/media-worker.js', readFileSync(new URL('../../bluefin-universal/media-worker.js', import.meta.url))]
])
const unexpected = []
const server = createServer((req, res) => {
  if (assets.has(req.url)) {
    res.writeHead(200, {'Content-Type':'application/javascript'})
    return res.end(assets.get(req.url))
  }
  if (req.url !== '/' && req.url !== '/favicon.ico') unexpected.push(req.url)
  res.writeHead(200, {'Content-Type':'text/html'})
  res.end('<!doctype html><title>Private storage test</title>')
})
await new Promise(resolve => server.listen(0,'127.0.0.1',resolve))
let browser
try {
  browser = await createRequire(import.meta.url)('playwright')[engine].launch()
  const origin = 'http://127.0.0.1:' + server.address().port
  const ctx = await browser.newContext()
  const page = await ctx.newPage()
  page.setDefaultTimeout(12000)
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  page.on('dialog', d => d.accept())
  async function unlock(namespace, key = 1) {
    await page.goto(origin)
    await page.evaluate(async ([namespace, key]) => {
      await navigator.serviceWorker.register('/media-worker.js')
      await navigator.serviceWorker.ready
      const mediaKey = await crypto.subtle.importKey('raw', new Uint8Array(32).fill(key),
        'AES-GCM', false, ['encrypt','decrypt'])
      window.bluefinConnectStorage = {namespace, mediaKey}
      const opts = new Map()
      window.bluefinPreferences = {getItem:k=>opts.get(k),setItem:(k,v)=>opts.set(k,v)}
      window.files = await import('/files.js')
    }, [namespace, key])
    await page.waitForFunction(() => !!navigator.serviceWorker.controller)
    return page.evaluate(async () => JSON.parse(await files.restoreFiles()))
  }
  assert.deepEqual(await unlock('one'),[])
  const n = 1048576 * 2 + 39
  // A deterministic, playable mono WAV crossing two encrypted block boundaries.
  const clip = Buffer.alloc(n,128)
  clip.write('RIFF'); clip.writeUInt32LE(n-8,4); clip.write('WAVEfmt ',8)
  clip.writeUInt32LE(16,16); clip.writeUInt16LE(1,20); clip.writeUInt16LE(1,22)
  clip.writeUInt32LE(44100,24); clip.writeUInt32LE(44100,28)
  clip.writeUInt16LE(1,32); clip.writeUInt16LE(8,34)
  clip.write('data',36); clip.writeUInt32LE(n-44,40)
  clip[1048576]=17; clip[n-1]=19
  await page.evaluate(() => {
    const add = document.createElement('button')
    add.textContent = 'Add a file'
    add.onclick = () => { window.selected = files.chooseFiles() }
    document.body.append(add)
  })
  const picker = page.waitForEvent('filechooser')
  await page.getByText('Add a file').click()
  await (await picker).setFiles({name:'private-title.wav',mimeType:'audio/wav',buffer:clip})
  const [[id,title]] = await page.evaluate(async () => JSON.parse(await selected))
  assert.equal(title,'private-title')
  assert.equal(await page.evaluate(async () => {
    const db = await new Promise(resolve => {const r = indexedDB.open('bluefin.media.v1.one'); r.onsuccess = () => resolve(r.result)})
    const rows = async store => new Promise(resolve => {
      const r = db.transaction(store).objectStore(store).getAll()
      r.onsuccess = () => resolve(r.result)
    })
    const meta = await rows('index'), parts = await rows('media')
    db.close()
    return parts.length === 3 && !new TextDecoder().decode(meta[0].data).includes('private-title') &&
      !new TextDecoder().decode(parts[0].data.slice(0,4)).startsWith('RIFF') &&
      new Set([...meta,...parts].map(o => String(o.iv))).size === 4
  }),true)
  assert.deepEqual(await unlock('two'),[])
  assert.deepEqual(await unlock('one',2),[])
  assert.equal((await unlock('one'))[0][0],id)
  const url = await page.evaluate(id => files.openFile(id), id)
  const other = await ctx.newPage()
  await other.goto(origin)
  await other.waitForFunction(() => !!navigator.serviceWorker.controller)
  assert.equal(await other.evaluate(async url => (await fetch(url)).status,url),403)
  await other.close()
  const range = value => page.evaluate(async ([url, value]) => {
    const r = await fetch(url,{headers:{Range:value}})
    return [r.status,r.headers.get('content-range'),Array.from(new Uint8Array(await r.arrayBuffer()))]
  },[url,value])
  assert.deepEqual(await range('bytes=1048575-1048577'),[206,'bytes 1048575-1048577/'+n,[128,17,128]])
  assert.deepEqual(await range('bytes=-2'),[206,'bytes '+(n-2)+'-'+(n-1)+'/'+n,[128,19]])
  assert.equal((await range('bytes=9999999-'))[0],416)
  await page.evaluate(url => {
    const a = document.createElement('audio')
    a.src = url
    a.muted = true
    document.body.append(a)
    return a.play()
  },url)
  await page.waitForFunction(() => document.querySelector('audio').currentTime > 0)
  await page.evaluate(url => { document.querySelector('audio').pause(); files.releaseFile(url) },url)
  assert.equal((await range('bytes=0-1'))[0],403)
  await page.evaluate(() => { window.closedSettings = files.storageSettings() })
  await page.getByText('Delete copy').click()
  await page.waitForFunction(() => files.fileRows() === '[]')
  await page.getByText('Done').click()
  assert.equal(await page.evaluate(() => closedSettings),'[]')
  assert.deepEqual(await unlock('one'),[])
  await page.evaluate(() => files.requestSettings())
  const address = page.locator('#request-site input')
  for (const raw of ['http://example.org','https://me:secret@example.org','https://example.org/?api_key=password']) {
    await address.fill(raw)
    await page.locator('#request-site button').first().click()
    assert.ok(await page.locator('#request-site [role=alert]').textContent())
  }
  await address.fill('https://example.org/requests/')
  await page.locator('#request-site button').first().click()
  assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.requestSite')), 'https://example.org/requests/')
  await page.evaluate(() => files.requestSettings())
  await page.getByRole('button',{name:'Remove', exact:true}).click()
  assert.equal(await page.evaluate(() => bluefinPreferences.getItem('bluefin.gpui.requestSite')), '')
  const result = await page.evaluate(async () => {
    const {setMeshMediaHandler} = await import('/mesh-platform.js')
    const {saveMedia} = await import('/provider.js')
    const url = 'https://library.invalid/Items/00000000-0000-4000-8000-000000000001/Download'
    const key = 'bluefin-mesh-v1:' + 'a'.repeat(64)
    let freed = 0, reads = 0
    setMeshMediaHandler(async (handle, method, target, range) => {
      if (handle !== key || method !== 'GET' || target !== url || range) throw Error()
      return {
        head:()=>JSON.stringify({status:200,headers:[['content-type','text/plain'],['content-length','7']]}),
        next:async()=>reads++ === 0 ? new TextEncoder().encode('chapter') : null,
        cancel:()=>{}, free:()=>{freed++}
      }
    })
    await saveMedia(url, key, 'Personal book')
    return [freed, reads]
  })
  assert.deepEqual(result,[1,2])
  const [book] = await unlock('one')
  assert.equal(book[5],true)
  assert.equal(await page.evaluate(id=>files.readTextFile(id),book[0]),'chapter')
  // The same three libraries are visible from three profiles. Only fresh
  // write grants count. No probes carry filenames, media, or account keys.
  const cases = JSON.parse(readFileSync(new URL('../../../crates/mesh-connect/src/account/download_cases.json', import.meta.url)))
  for (const {account:person,local,reports,expected} of cases) {
    await unlock('profile-'+person,person.charCodeAt(0))
    await page.evaluate(({local,offers})=>{
      const GiB = 1024**3
      Object.defineProperty(navigator.storage,'estimate',{writable:true,value:async()=>({quota:(local+1)*GiB,usage:GiB})})
      const reports = window.reports = Object.fromEntries(Object.entries(offers).map(
        ([id,[gib,populated,writable]])=>[id,{available:gib*GiB,populated,writable}]
      ))
      const log = window.log = []
      const host = id => async (command,bytes) => {
        const {op} = JSON.parse(command)
        log.push([id,op])
        const report = reports[id]
        if (op==='status') return JSON.stringify({...report,used:0,unlimited:true,items:[]})
        if (op==='capacity') {
          if (command!==JSON.stringify({op:'capacity'}) || bytes.length) throw Error('unexpected probe data')
          if (report.offline) throw Error('offline')
          return JSON.stringify(report)
        }
        if (!report.writable || op===report.reject) throw Error('revoked')
        if (new TextDecoder().decode(bytes).includes('private test')) throw Error('cleartext')
        return JSON.stringify({})
      }
      files.setStorageHost(host('B'),'b'.repeat(64),async()=>['A','B','C'].map(id=>[
        id.toLowerCase().repeat(64),'Library '+id,host(id)
      ]))
      window.save = plan=>bluefinLocalDownloads.save(new Response('private test',{
        headers:{'content-type':'text/plain','content-length':'12'}
      }),'private test.txt',plan)
      window.openStorage = ()=>{ window.done = files.storageSettings() }
      openStorage()
    },{local,offers:reports})
    const selector = page.getByLabel('Download media to')
    assert.equal(await selector.inputValue(),'auto')
    await page.locator('#download-location').filter({hasText:'Library '+expected}).waitFor()
    await page.getByText(/No Bluefin limit/).waitFor()
    await page.getByText('Done',{exact:true}).click()
    const writes = () => page.evaluate(()=>log.filter(([,op])=>!['capacity','status'].includes(op)))
    await page.evaluate(async()=>{await done;log.length=0;await save()})
    assert.deepEqual(await writes(),['start','append','finish'].map(op=>[expected,op]))
    assert.equal(await page.evaluate(()=>files.fileRows()),'[]')
    if(person!=='B') continue
    // Prefer our own writable library over a much larger sponsored space.
    await page.evaluate(async()=>{log.length=0;reports.A.personal=true;await save()})
    assert.deepEqual(await writes(),['start','append','finish'].map(op=>['B',op]))
    await page.evaluate(async()=>{
      log.length=0
      const estimate = navigator.storage.estimate
      navigator.storage.estimate = async()=>({quota:0,usage:0})
      reports.B.writable=reports.C.writable=false
      await save()
      navigator.storage.estimate=estimate
    })
    assert.deepEqual(await writes(),['start','append','finish'].map(op=>['A',op]))
    await page.evaluate(async()=>{log.length=0;await save()})
    assert.deepEqual(await writes(),[])
    assert.equal(await page.evaluate(()=>JSON.parse(files.fileRows()).length),1)
    await page.evaluate(async()=>{
      log.length=0
      reports.B.writable=reports.C.writable=true
      delete reports.A.personal
      reports.A.offline=true
      await save()
    })
    assert.deepEqual(await writes(),['start','append','finish'].map(op=>['B',op]))
    await page.evaluate(async()=>{
      log.length=0
      reports.A.offline=false
      reports.A.available=20
      reports.B.writable=false
      reports.C.available=-1
      await save()
    })
    assert.deepEqual(await writes(),[])
    assert.equal(await page.evaluate(()=>JSON.parse(files.fileRows()).length),2)
    await page.evaluate(async()=>{
      log.length=0
      reports.B.writable=true
      reports.B.reject='start'
      await save()
    })
    assert.deepEqual(await writes(),[['B','start']])
    assert.equal(await page.evaluate(()=>JSON.parse(files.fileRows()).length),3)
    assert.equal(await page.evaluate(async()=>{
      log.length=0
      reports.B.reject='append'
      return save().then(()=>false,()=>true)
    }),true)
    assert.deepEqual(await writes(),['start','append','delete'].map(op=>['B',op]))
    assert.equal(await page.evaluate(()=>JSON.parse(files.fileRows()).length),3)
    await page.evaluate(()=>{delete reports.B.reject;openStorage()})
    await selector.selectOption('local')
    await page.getByText('Done',{exact:true}).click()
    await page.evaluate(async()=>{await done;log.length=0;await save()})
    assert.deepEqual(await page.evaluate(()=>log),[])
    await page.evaluate(()=>openStorage())
    assert.equal(await selector.inputValue(),'local')
    await selector.selectOption('remote')
    await page.getByText('Done',{exact:true}).click()
    await page.evaluate(async()=>{await done;log.length=0;reports.A.available=2**42;await save()})
    assert.deepEqual(await writes(),['start','append','finish'].map(op=>['B',op]))
    assert.equal(await page.evaluate(async()=>{
      const plan=bluefinLocalDownloads.plan()
      files.setStorageHost(null,'')
      return save(plan).then(()=>false,()=>true)
    }),true)
    assert.equal(await page.evaluate(()=>JSON.parse(files.fileRows()).length),4)
  }
  console.log(engine,'automatic storage, private profile grants, fallback, revocation, and pinned destinations passed')
  assert.deepEqual(errors,[])
  assert.deepEqual(unexpected,[])
  console.log(engine,'encrypted import, isolated restore, HEAD/ranges, playback, deletion, site validation, simulated mesh download and book restore passed')
} finally { await browser?.close(); server.close() }
